// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! How a voice is heard from where the player is: its loudness, its place, the noise of a weak
//! radio, and what the other sounds do meanwhile.
//!
//! Rules: `docs/specs/net-voice.md` §6.2, §6.3.

use abyssal_audio::Spatial;
use abyssal_audio::spatial::{Listener, distance_gain, near_of};
use abyssal_net::voice::Hearing;
use abyssal_sim::sim::crew::voice::VOICE_RANGE;

/// The range of a radio nobody can find (px).
// Matches original behaviour: a headset's range.
const USUAL_RADIO: f32 = 35_000.0;
/// Part of a radio's range that is free of noise.
const CLEAR_PART: f32 = 0.4;
/// Whoever controls nobody hears twice as far.
const SPECTATOR_REACH: f32 = 2.0;
/// How loud a voice must be for the others to make room, and how near its speaker, in near ranges.
const NOTICED: f32 = 0.1;
const NOTICED_WITHIN: f32 = 1.125;
/// The volume of the other sounds then, and seconds until they come back.
const DUCKED: f32 = 0.5;
const DUCKED_FOR: f32 = 0.2;
/// A step of their return, and what is left of the difference after it.
const STEP: f32 = 1.0 / 60.0;
const RETURN: f32 = 0.9;

/// The living character of a speaker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// Where it is (world px).
    pub position: [f32; 2],
    /// Speech impediment, 0–100.
    pub impediment: f32,
    /// The range of the radio it can talk through.
    pub radio: Option<f32>,
}

/// What a message settles until the next one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tuning {
    /// Heard over the radio.
    pub radio: bool,
    /// Where the voice begins to fade, and where it is gone (px).
    pub near: f32,
    /// See [`Self::near`].
    pub far: f32,
    /// The share of the noise, 0–1.
    pub noise: f32,
    /// Sounds like a radio.
    pub radio_filter: bool,
    /// Sounds as if through a wall.
    pub muffled: bool,
}

impl Tuning {
    /// Of a speaker with a living character. `muffled`: whether a wall is in between; `spectating`:
    /// the player controls nobody; `filters`: the player wants radios and walls to be heard.
    pub fn new(
        body: &Body,
        hearing: Hearing,
        muffled: impl FnOnce() -> bool,
        spectating: bool,
        filters: bool,
    ) -> Self {
        let clear = 1.0 - body.impediment / 100.0;
        let reach = clear * if spectating { SPECTATOR_REACH } else { 1.0 };
        let range = if hearing.radio {
            body.radio.unwrap_or(USUAL_RADIO)
        } else {
            VOICE_RANGE
        };
        let far = range * reach;
        let weak = ((hearing.distance - CLEAR_PART) / (1.0 - CLEAR_PART)).max(0.0);
        Self {
            radio: hearing.radio,
            near: near_of(far),
            far,
            noise: if hearing.radio && !spectating {
                weak * weak
            } else {
                0.0
            },
            radio_filter: hearing.radio && filters,
            muffled: !hearing.radio && !spectating && filters && muffled(),
        }
    }
}

/// How a voice sounds in this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mix {
    /// Before the volume settings.
    pub gain: f32,
    /// Gain of the radio's noise.
    pub noise: f32,
    /// Where it comes from.
    pub place: Option<Spatial>,
}

impl Mix {
    /// From everywhere, as loud as it is: the lobby, spectators.
    pub const PLAIN: Self = Self {
        gain: 1.0,
        noise: 0.0,
        place: None,
    };

    /// Of a speaker with a living character. `lost`: the part of a voice that does not arrive
    /// without a radio; `directional`: the player wants voices to come from their speakers.
    pub fn new(
        body: &Body,
        tuning: &Tuning,
        lost: impl FnOnce() -> f32,
        listener: &Listener,
        directional: bool,
    ) -> Self {
        let mut gain = 1.0;
        let place = directional.then_some(Spatial {
            position: body.position,
            near: tuning.near,
            far: tuning.far,
        });
        if !directional {
            gain = distance_gain(listener.distance(body.position), tuning.near, tuning.far);
        }
        if !tuning.radio {
            gain *= 1.0 - lost();
        }
        Self {
            gain: gain * (1.0 - tuning.noise),
            noise: gain * tuning.noise,
            place,
        }
    }

    /// Whether this voice, `amplitude` loud, makes the other sounds step back. `who`: the living
    /// character of the speaker, whether or not the voice comes from its place.
    pub fn is_noticed(
        &self,
        who: Option<(&Body, &Tuning)>,
        amplitude: f32,
        volume: f32,
        listener: &Listener,
    ) -> bool {
        let near = who.is_none_or(|(b, t)| listener.distance(b.position) < t.near * NOTICED_WITHIN);
        near && amplitude * self.gain * volume.min(1.0) > NOTICED
    }
}

/// The volume of everything that is not a voice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    gain: f32,
    since: f32,
    rest: f32,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            gain: 1.0,
            since: 0.0,
            rest: 0.0,
        }
    }
}

impl Room {
    /// Somebody speaks.
    pub fn make(&mut self) {
        (self.gain, self.since) = (DUCKED, 0.0);
    }

    /// Lets time pass; returns the volume.
    pub fn step(&mut self, dt: f32, wanted: bool) -> f32 {
        if !wanted {
            *self = Self::default();
        }
        self.rest = (self.rest + dt).min(1.0);
        while self.rest >= STEP {
            self.rest -= STEP;
            self.since += STEP;
            if self.since > DUCKED_FOR {
                self.gain = 1.0 - (1.0 - self.gain) * RETURN;
            }
        }
        if self.gain > 0.999 {
            self.gain = 1.0;
        }
        self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(x: f32) -> Body {
        Body {
            position: [x, 0.0],
            impediment: 0.0,
            radio: Some(10_000.0),
        }
    }

    fn heard(distance: f32, radio: bool) -> Hearing {
        Hearing { distance, radio }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_radio_gets_noisy_in_the_last_part_of_its_range() {
        let tune = |distance, spectating| {
            let wall = || panic!("walls do not matter to a radio");
            Tuning::new(&body(0.0), heard(distance, true), wall, spectating, true)
        };
        let near = tune(0.4, false);
        assert_eq!((near.noise, near.near, near.far), (0.0, 4000.0, 10_000.0));
        assert!(near.radio_filter && !near.muffled);
        assert!(close(tune(0.7, false).noise, 0.25));
        assert!(close(tune(1.0, false).noise, 1.0));
        let watching = tune(1.0, true);
        assert_eq!((watching.noise, watching.far), (0.0, 20_000.0));
        let unknown = Body {
            radio: None,
            impediment: 50.0,
            ..body(0.0)
        };
        let t = Tuning::new(&unknown, heard(0.0, true), || false, false, false);
        assert_eq!((t.far, t.radio_filter), (17_500.0, false));
    }

    #[test]
    fn walls_muffle_only_voices_and_only_if_wanted() {
        let tune = |spectating, filters| {
            Tuning::new(&body(0.0), heard(0.2, false), || true, spectating, filters).muffled
        };
        assert!(tune(false, true));
        assert!(!tune(true, true) && !tune(false, false));
    }

    #[test]
    fn loudness_comes_from_the_place_or_from_the_distance() {
        let listener = Listener::new([0.0, 0.0], 1.0);
        let b = body(700.0);
        let t = Tuning::new(&b, heard(0.7, false), || false, false, true);
        let placed = Mix::new(&b, &t, || 0.7, &listener, true);
        assert!(close(placed.gain, 0.3), "the mixer does the distance");
        let expected = Spatial {
            position: [700.0, 0.0],
            near: 400.0,
            far: 1000.0,
        };
        assert_eq!(placed.place, Some(expected));
        let plain = Mix::new(&b, &t, || 0.7, &listener, false);
        assert_eq!(plain.place, None);
        // 707.1 px away: 0.488 of the range between near and far is left.
        assert!(close(plain.gain, 0.3 * 0.4882), "{}", plain.gain);
    }

    #[test]
    fn noise_takes_from_the_voice() {
        let listener = Listener::new([0.0, 0.0], 1.0);
        let b = body(100.0);
        let t = Tuning::new(&b, heard(0.7, true), || false, false, true);
        let mix = Mix::new(&b, &t, || panic!("a radio loses nothing"), &listener, true);
        assert!(close(mix.gain, 0.75) && close(mix.noise, 0.25));
    }

    #[test]
    fn other_sounds_step_back_for_a_near_voice_and_return() {
        let listener = Listener::new([0.0, 0.0], 1.0);
        let noticed = |x: f32, amplitude, directional| {
            let b = body(x);
            let t = Tuning::new(&b, heard(0.4, false), || false, false, true);
            let mix = Mix::new(&b, &t, || 0.0, &listener, directional);
            mix.is_noticed(Some((&b, &t)), amplitude, 0.5, &listener)
        };
        for directional in [true, false] {
            assert!(noticed(400.0, 0.5, directional));
            assert!(!noticed(500.0, 0.5, directional), "too far");
            assert!(!noticed(0.0, 0.15, directional), "too quiet");
        }
        assert!(
            Mix::PLAIN.is_noticed(None, 0.15, 2.0, &listener),
            "the lobby"
        );

        let mut room = Room::default();
        assert_eq!(room.step(1.0, true), 1.0);
        room.make();
        assert_eq!(room.step(0.19, true), 0.5);
        let back = room.step(0.05, true);
        assert!((0.55..0.7).contains(&back), "{back}");
        assert_eq!(room.step(1.0, true), 1.0);
        room.make();
        assert_eq!(room.step(0.0, false), 1.0, "the player does not want it");
    }
}
