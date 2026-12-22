// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The item repair loop: the `repair` sound tag at every item someone is
//! fixing, restarted whenever it is not playing, faded out when the fixing
//! ends. Rules: `docs/specs/repair.md` §9, `docs/specs/world-audio.md` §2.1
//! (form B).

use abyssal_core::collections::HashMap;

use abyssal_audio::VoiceId;
use abyssal_sim::EntityId;

use super::out::Output;

/// Starts the loop sound at a world position.
pub type StartLoop<'a> = dyn FnMut(&mut dyn Output, [f32; 2]) -> Option<VoiceId> + 'a;

/// The repair loops by item.
#[derive(Debug, Default)]
pub struct RepairLoops {
    voices: HashMap<EntityId, VoiceId>,
}

impl RepairLoops {
    /// One tick: `wanted` are the items being fixed with their world
    /// positions; `start` plays the tag at a position.
    pub fn update(
        &mut self,
        wanted: &[(EntityId, [f32; 2])],
        out: &mut dyn Output,
        start: &mut StartLoop<'_>,
    ) {
        for &(item, position) in wanted {
            match self.voices.get(&item) {
                Some(&v) if out.playing(v) => out.set_position(v, position),
                _ => match start(out, position) {
                    Some(v) => {
                        self.voices.insert(item, v);
                    }
                    None => {
                        self.voices.remove(&item);
                    }
                },
            }
        }
        let ended: Vec<EntityId> = self
            .voices
            .keys()
            .filter(|k| !wanted.iter().any(|(w, _)| w == *k))
            .copied()
            .collect();
        for item in ended {
            if let Some(v) = self.voices.remove(&item) {
                out.fade_out(v);
            }
        }
    }

    /// Is a loop running for the item?
    #[cfg(test)]
    pub fn playing(&self, item: EntityId) -> bool {
        self.voices.contains_key(&item)
    }
}

#[cfg(test)]
mod tests {
    use super::super::out::{FakeOut, Play};
    use super::*;

    fn start(out: &mut dyn Output, p: [f32; 2]) -> Option<VoiceId> {
        out.play(Play::at(
            std::sync::Arc::new(abyssal_audio::SoundData {
                channels: 1,
                rate: 44_100,
                samples: vec![0.0; 16],
            }),
            p,
            500.0,
            1.0,
        ))
    }

    #[test]
    fn loop_starts_restarts_and_fades() {
        let mut loops = RepairLoops::default();
        let mut out = FakeOut::default();
        let item = EntityId(5);
        loops.update(&[(item, [1.0, 2.0])], &mut out, &mut start);
        assert_eq!(out.started.len(), 1, "started");
        assert!(loops.playing(item));
        loops.update(&[(item, [3.0, 2.0])], &mut out, &mut start);
        assert_eq!(out.started.len(), 1, "kept, not restarted");
        let v = out.started[0].0;
        assert_eq!(out.live[&v].position, Some([3.0, 2.0]), "follows the item");
        // The clip ended while still fixing: restarted.
        out.finish(v);
        loops.update(&[(item, [3.0, 2.0])], &mut out, &mut start);
        assert_eq!(out.started.len(), 2, "restarted");
        // Fixing ended: faded out.
        let v2 = out.started[1].0;
        loops.update(&[], &mut out, &mut start);
        assert_eq!(out.faded, vec![v2]);
        assert!(!loops.playing(item));
    }
}
