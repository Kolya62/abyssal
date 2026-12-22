// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rope sounds: the snap sound at both ends when a rope snaps, and the
//! looping reel sound at the source while the rope reels in.
//!
//! Rules: `docs/specs/ropes.md` §7.1 step 4, §12; `docs/specs/world-audio.md`
//! §6.7 (Rope row). Single player only: the multiplayer client decisions
//! (`ropes.md` "Decisions for the user") are not taken here.

use abyssal_core::collections::HashMap;

use abyssal_audio::VoiceId;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::round_sound::{RoundSound, parse_round_sound};
use abyssal_sim::sim::ropes::RopeEvent;
use abyssal_sim::sim::ropes::rules::reel_sound;
use abyssal_sim::{EntityId, Simulation};

use super::out::Play;
use super::play_round;
use super::weapons::{PathResolve, Play2};

/// The two sounds of a rope prefab.
#[derive(Debug, Clone, Default)]
struct Sounds {
    snap: Option<RoundSound>,
    reel: Option<RoundSound>,
}

/// Rope sound state: sounds per prefab and the reel channels.
#[derive(Debug, Default)]
pub struct RopeAudio {
    sounds: HashMap<usize, Sounds>,
    reels: HashMap<EntityId, VoiceId>,
}

impl RopeAudio {
    fn sounds(
        &mut self,
        prefabs: &MapPrefabs,
        prefab: usize,
        resolve: &PathResolve,
        p: &mut Play2<'_, '_>,
    ) -> Sounds {
        if let Some(s) = self.sounds.get(&prefab) {
            return s.clone();
        }
        let el = prefabs.items.get(prefab).and_then(|p| {
            p.components
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case("rope"))
                .map(|c| c.element.clone())
        });
        let mut errors = Vec::new();
        let mut pick = |name: &str| {
            el.as_ref()
                .and_then(|e| e.children.iter().find(|c| c.is(name)))
                .and_then(|c| parse_round_sound(c, &|raw: &str| resolve(raw), &mut errors))
        };
        let s = Sounds {
            snap: pick("snapsound"),
            reel: pick("reelsound"),
        };
        for e in errors {
            tracing::warn!("rope sounds of prefab {prefab}: {e}");
        }
        for r in [&s.snap, &s.reel].into_iter().flatten() {
            p.decoder.request(&r.path);
        }
        self.sounds.insert(prefab, s.clone());
        s
    }

    /// One tick: snap sounds of this tick's events, reel loops of the
    /// ropes that reeled in the previous update.
    pub(super) fn tick(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        events: &[RopeEvent],
        resolve: &PathResolve,
        p: &mut Play2<'_, '_>,
    ) {
        for e in events {
            let RopeEvent::Snapped {
                prefab,
                source,
                target,
                ..
            } = e;
            let s = self.sounds(prefabs, *prefab, resolve, p);
            if let Some(snap) = &s.snap {
                for at in [*source, *target] {
                    play_round(snap, None, at, None, p.cx, p.out, p.decoder, p.rng);
                }
            }
        }
        let mut live = Vec::new();
        for r in sim.ropes() {
            if !r.reeling || r.snapped {
                continue;
            }
            let s = self.sounds(prefabs, r.prefab, resolve, p);
            let Some(reel) = s.reel else {
                continue;
            };
            let (gain, pitch) = reel_sound(&r.def, r.length);
            live.push(r.item);
            match self.reels.get(&r.item) {
                Some(&v) => {
                    p.out.set_position(v, r.start);
                    p.out.set_gain(v, gain * reel.volume);
                    p.out.set_pitch(v, pitch);
                }
                None => {
                    let Some(data) = p.decoder.get(&reel.path) else {
                        continue;
                    };
                    let play = Play {
                        looping: true,
                        pitch,
                        muffled: p.cx.muffled(r.start, reel.range, None),
                        ..Play::at(data, r.start, reel.range, gain * reel.volume)
                    };
                    if let Some(v) = p.out.play(play) {
                        self.reels.insert(r.item, v);
                    }
                }
            }
        }
        // Not reeling any more: fade out.
        let stale: Vec<EntityId> = self
            .reels
            .keys()
            .copied()
            .filter(|k| !live.contains(k))
            .collect();
        for k in stale {
            if let Some(v) = self.reels.remove(&k) {
                p.out.fade_out(v);
            }
        }
    }
}
