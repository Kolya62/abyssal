// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who hears whose voice in a round, and how well: the voice-chat counterpart of the hearing rules
//! of [`super::chat`].
//! Rules: docs/specs/net-voice.md §5, §6.2; docs/specs/chat.md §1, §3.1.

use bevy_ecs::prelude::{Entity, World};

use super::chat::{Ear, Radio, Speaker, Speech, connected_hulls, garble_amount};
use super::{blocked_between, ear_of, entity_of, impediment_of, radios_of, speaker_of};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::characters::Character;

/// How far a voice carries without a radio (px).
// Matches original behaviour: voices carry less far than spoken text (2200).
pub const VOICE_RANGE: f32 = 1000.0;
/// What a wall in between multiplies the distance by.
// Matches original behaviour: 2 for voices, 3 for text.
const OBSTRUCTION: f32 = 2.0;

/// How a voice reaches a listener.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hearing {
    /// 0 right beside the speaker, 1 at the end of the range.
    pub distance: f32,
    /// Over the radio.
    pub radio: bool,
}

impl Hearing {
    /// Loud and clear, as in the lobby.
    pub const CLEAR: Self = Self {
        distance: 0.0,
        radio: false,
    };
}

/// Who listens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Listener {
    /// A living character.
    Character(EntityId),
    /// Somebody who looks at a place (world px).
    Spectator([f32; 2]),
}

/// The radio a speaker uses: of those that work the one that reaches farthest.
fn usable(radios: &[Radio]) -> Option<&Radio> {
    let working = radios.iter().filter(|r| !r.jammed);
    working.reduce(|best, r| if r.range > best.range { r } else { best })
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Part of a range a distance makes up, at most 1.
fn share(distance: f32, range: f32) -> f32 {
    if range > 0.0 {
        (distance / range).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The rules for a living speaker. `listener` is a character, or else the place a spectator looks
/// at; `garbled` tells how much walls and distance swallow between the two characters.
fn reaches(
    speaker: &Speaker,
    listener: Result<&Speaker, [f32; 2]>,
    local_only: bool,
    garbled: impl FnOnce() -> f32,
) -> Option<Hearing> {
    if speaker.impediment >= 100.0 {
        return None;
    }
    let within = |distance: f32, radio| (distance < 1.0).then_some(Hearing { distance, radio });
    let from = speaker.ear.pos;
    let radio = usable(&speaker.radios).filter(|_| !local_only);
    match (listener, radio) {
        // Whoever only watches needs no radio of their own.
        (Err(at), Some(radio)) => within(share(apart(from, at), radio.range), true),
        (Err(at), None) => within(share(apart(from, at), VOICE_RANGE), false),
        (Ok(listener), Some(radio))
            if usable(&listener.radios).is_some_and(|r| r.can_receive(radio)) =>
        {
            Some(Hearing {
                distance: share(apart(from, listener.ear.pos), radio.range),
                radio: true,
            })
        }
        (Ok(_), _) => within(garbled(), false),
    }
}

/// How much of a voice is lost between two ears.
fn lost_between(world: &World, listener: &Ear, speaker: &Ear) -> f32 {
    garble_amount(
        Some(listener),
        Some(speaker),
        VOICE_RANGE,
        OBSTRUCTION,
        &|hull: Entity| connected_hulls(world, hull),
        &|| blocked_between(world, speaker, listener),
    )
}

impl Simulation {
    /// How `listener` hears the living character `speaker` talk; `None` if not at all.
    #[must_use]
    pub fn voice_reaches(
        &self,
        speaker: EntityId,
        listener: Listener,
        local_only: bool,
    ) -> Option<Hearing> {
        let world = self.world();
        let s = speaker_of(world, speaker)?;
        match listener {
            Listener::Spectator(at) => reaches(&s, Err(at), local_only, || 1.0),
            Listener::Character(id) => {
                let l = speaker_of(world, id)?;
                let garbled = || lost_between(world, &l.ear, &s.ear);
                reaches(&s, Ok(&l), local_only, garbled)
            }
        }
    }

    /// How much of the voice of `speaker` is lost on the way to `listener`, without a radio: 0
    /// nothing, 1 everything.
    #[must_use]
    pub fn voice_lost(&self, speaker: EntityId, listener: EntityId) -> f32 {
        let world = self.world();
        let ear = |id| ear_of(world, entity_of(world, id)?);
        match (ear(listener), ear(speaker)) {
            (Some(l), Some(s)) => lost_between(world, &l, &s),
            _ => 0.0,
        }
    }

    /// The range of the radio a character can talk through.
    #[must_use]
    pub fn voice_radio(&self, character: EntityId) -> Option<f32> {
        let radios = radios_of(self.world(), character);
        usable(&radios).map(|r| r.range)
    }

    /// The speech impediment of a character, 0–100.
    #[must_use]
    pub fn speech_impediment(&self, character: EntityId) -> f32 {
        impediment_of(self.world(), character)
    }

    /// Tells how loud a player talks right now (0–1): monsters hear it (`ai-core.md` §4.7.1).
    pub fn set_voice_loudness(&mut self, character: EntityId, loudness: f32) {
        let world = self.world_mut();
        let Some(e) = entity_of(world, character) else {
            return;
        };
        if world.get::<Character>(e).is_none() {
            return;
        }
        let loudness = loudness.clamp(0.0, 1.0);
        if let Some(mut speech) = world.get_mut::<Speech>(e) {
            speech.voice_loudness = loudness;
        } else if loudness > 0.0 {
            world.entity_mut(e).insert(Speech {
                voice_loudness: loudness,
                ..Speech::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radio(at: [f32; 2], range: f32, channel: i32) -> Radio {
        Radio {
            item: EntityId(1),
            pos: at,
            range,
            channel,
            team: "Team1".to_owned(),
            allow_cross_team: false,
            jammed: false,
            memory: [0; 10],
        }
    }

    fn person(at: [f32; 2], radios: Vec<Radio>) -> Speaker {
        Speaker {
            ear: Ear {
                pos: at,
                hull: None,
                sub: None,
            },
            alive: true,
            has_inventory: true,
            impediment: 0.0,
            radios,
        }
    }

    fn hearing(distance: f32, radio: bool) -> Option<Hearing> {
        Some(Hearing { distance, radio })
    }

    #[test]
    fn a_radio_carries_farther_than_the_voice() {
        let here = [0.0, 0.0];
        let far = [5000.0, 0.0];
        let a = person(here, vec![radio(here, 10_000.0, 1)]);
        let b = person(far, vec![radio(far, 10_000.0, 1)]);
        let nothing = || 1.0;
        assert_eq!(reaches(&a, Ok(&b), false, nothing), hearing(0.5, true));
        assert_eq!(reaches(&a, Ok(&b), true, nothing), None, "local only");
        let other = person(far, vec![radio(far, 10_000.0, 2)]);
        assert_eq!(reaches(&a, Ok(&other), false, nothing), None);
        // Beside each other the channel does not matter, nor does a radio.
        let half = || 0.5;
        assert_eq!(reaches(&a, Ok(&other), false, half), hearing(0.5, false));
        let bare = person(here, Vec::new());
        assert_eq!(reaches(&bare, Ok(&b), false, half), hearing(0.5, false));
    }

    #[test]
    fn a_jammed_radio_is_no_radio() {
        let here = [0.0, 0.0];
        let mut jammed = radio(here, 10_000.0, 1);
        jammed.jammed = true;
        let weak = radio(here, 6000.0, 1);
        let a = person(here, vec![jammed.clone(), weak]);
        let b = person([3000.0, 0.0], vec![radio([3000.0, 0.0], 100.0, 1)]);
        assert_eq!(reaches(&a, Ok(&b), false, || 1.0), hearing(0.5, true));
        let deaf = person([3000.0, 0.0], vec![jammed]);
        assert_eq!(reaches(&a, Ok(&deaf), false, || 1.0), None);
    }

    #[test]
    fn spectators_hear_where_they_look() {
        let here = [100.0, 0.0];
        let a = person(here, vec![radio(here, 10_000.0, 1)]);
        let at = |x: f32| Err([x, 0.0]);
        assert_eq!(reaches(&a, at(1100.0), false, || 1.0), hearing(0.1, true));
        assert_eq!(reaches(&a, at(600.0), true, || 1.0), hearing(0.5, false));
        assert_eq!(reaches(&a, at(1100.0), true, || 1.0), None);
        assert_eq!(reaches(&a, at(20_000.0), false, || 1.0), None);
    }

    #[test]
    fn who_cannot_speak_is_not_heard() {
        let mut a = person([0.0, 0.0], vec![radio([0.0, 0.0], 10_000.0, 1)]);
        let b = person([10.0, 0.0], Vec::new());
        a.impediment = 99.0;
        assert!(reaches(&a, Ok(&b), false, || 0.0).is_some());
        a.impediment = 100.0;
        assert_eq!(reaches(&a, Ok(&b), false, || 0.0), None);
        assert_eq!(reaches(&a, Err([0.0, 0.0]), false, || 0.0), None);
    }
}
