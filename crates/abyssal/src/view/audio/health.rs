// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Health sounds of the controlled character: the drowning sound when the
//! oxygen runs out and the heartbeat while short of oxygen.
//!
//! Rules: `docs/specs/character-health.md` §9.3 (**[client]** items),
//! sound kinds from `docs/specs/world-audio.md` §2.6.1.

use abyssal_sim::EntityId;

/// Oxygen below which the heart beats audibly (`character-health.md` §2).
// Matches original behaviour: low oxygen threshold 50.
const LOW_OXYGEN: f32 = 50.0;

/// The controlled character's health as the sounds need it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HealthHearing {
    /// The character.
    pub id: EntityId,
    /// Oxygen amount (−100…100).
    pub oxygen: f32,
    /// Unconscious.
    pub unconscious: bool,
    /// The head preset is tagged `female` (`character-info.md` §1).
    pub female: bool,
}

/// Heartbeat and drowning state of the controlled character.
#[derive(Debug, Clone, Default)]
pub struct HealthSounds {
    owner: Option<EntityId>,
    prev_oxygen: f32,
    /// Seconds to the next beat.
    timer: f32,
    /// The next beat is a diastole.
    diastole: bool,
}

impl HealthSounds {
    /// One tick: the sound kinds to play now (`drownmale` or
    /// `drownfemale`, `heartbeatsystole`, `heartbeatdiastole`). `None` = no living
    /// controlled character.
    pub fn step(&mut self, c: Option<HealthHearing>, dt: f32) -> Vec<&'static str> {
        let Some(c) = c else {
            self.owner = None;
            return Vec::new();
        };
        if self.owner != Some(c.id) {
            *self = Self {
                owner: Some(c.id),
                prev_oxygen: c.oxygen,
                ..Self::default()
            };
        }
        let mut play = Vec::new();
        // Oxygen crossing from > 0 to ≤ 0: the set of the head's gender
        // (`character-info.md` §1: gendered sounds follow the head preset
        // tags; UNVERIFIED which set a head without either tag gets).
        if self.prev_oxygen > 0.0 && c.oxygen <= 0.0 {
            play.push(if c.female { "drownfemale" } else { "drownmale" });
        }
        self.prev_oxygen = c.oxygen;
        if c.unconscious || c.oxygen >= LOW_OXYGEN {
            self.timer = 0.0;
            self.diastole = false;
            return play;
        }
        self.timer -= dt;
        if self.timer <= 0.0 {
            // The gaps shorten as the oxygen falls (lerp by oxygen / 30):
            // systole → diastole 0.18–0.3 s, diastole → systole 0.3–0.5 s.
            let t = (c.oxygen / 30.0).clamp(0.0, 1.0);
            if self.diastole {
                play.push("heartbeatdiastole");
                self.timer = 0.3 + 0.2 * t;
            } else {
                play.push("heartbeatsystole");
                self.timer = 0.18 + 0.12 * t;
            }
            self.diastole = !self.diastole;
        }
        play
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn hearing(oxygen: f32) -> Option<HealthHearing> {
        Some(HealthHearing {
            id: EntityId(1),
            oxygen,
            unconscious: false,
            female: false,
        })
    }

    #[test]
    fn drowning_plays_once_when_oxygen_runs_out() {
        let mut s = HealthSounds::default();
        assert!(!s.step(hearing(5.0), DT).contains(&"drownmale"));
        assert!(s.step(hearing(0.0), DT).contains(&"drownmale"));
        assert!(!s.step(hearing(-5.0), DT).contains(&"drownmale"));
        // A new character does not drown on its first tick.
        let mut s = HealthSounds::default();
        assert!(!s.step(hearing(-5.0), DT).contains(&"drownmale"));
        // A female head drowns with the female set.
        let mut s = HealthSounds::default();
        let female = |oxygen| {
            Some(HealthHearing {
                female: true,
                ..hearing(oxygen).expect("hearing")
            })
        };
        assert!(!s.step(female(5.0), DT).contains(&"drownfemale"));
        let played = s.step(female(0.0), DT);
        assert!(played.contains(&"drownfemale") && !played.contains(&"drownmale"));
    }

    #[test]
    fn heartbeat_below_fifty_alternates_and_speeds_up() {
        let mut s = HealthSounds::default();
        assert!(s.step(hearing(80.0), DT).is_empty());
        let mut beats = Vec::new();
        let mut first_gap = None;
        for i in 0..120 {
            for b in s.step(hearing(30.0), DT) {
                if b == "heartbeatdiastole" && first_gap.is_none() {
                    first_gap = Some(i);
                }
                beats.push(b);
            }
        }
        assert_eq!(beats[0], "heartbeatsystole");
        assert_eq!(beats[1], "heartbeatdiastole");
        // Oxygen 30: 0.3 s from systole to diastole (18 ticks).
        assert!(matches!(first_gap, Some(18 | 19)), "{first_gap:?}");
        // Two seconds at 0.3 + 0.5 s per beat pair: beats at about 0,
        // 0.3, 0.8, 1.1, 1.6 and 1.9 s.
        assert_eq!(beats.len(), 6, "{beats:?}");
        let mut fast = HealthSounds::default();
        let n: usize = (0..120).map(|_| fast.step(hearing(-20.0), DT).len()).sum();
        assert!(n > beats.len() + 1, "{n}");
        // Unconscious: no heartbeat.
        let mut s = HealthSounds::default();
        let c = Some(HealthHearing {
            id: EntityId(1),
            oxygen: 10.0,
            unconscious: true,
            female: false,
        });
        assert!(s.step(c, DT).is_empty());
    }
}
