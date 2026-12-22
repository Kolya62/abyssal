// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Particles drawn in a moving frame: turret launch particles follow the
//! barrel (an Abyssal deviation, user decision 2026-12-21).
//!
//! Rules: `docs/specs/particles.md` §6.2 (Abyssal note: attachment),
//! `docs/specs/turrets.md` §13 (Abyssal deviation: launch particles follow
//! the barrel).
//!
//! The particle is simulated unchanged in the frame it was emitted in;
//! only its drawn position and rotation are mapped from the frame's pose at
//! emission to its current pose, so nothing the pool decides (culling,
//! collision, slots) depends on the attachment.

use abyssal_core::collections::HashSet;

use abyssal_sim::EntityId;

use super::{Env, Particle, ParticleSystem};

/// A particle's attachment to a moving frame (a turret's barrel).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attachment {
    /// The frame's owner (the turret item).
    pub anchor: EntityId,
    /// The frame's origin at emission. Given in world coordinates on
    /// creation; stored in the particle's own frame (hidden frame inside a
    /// hull) like its position, so differences of the two are meaningful.
    pub origin: [f32; 2],
    /// The frame's rotation at emission (rad, clockwise, `turrets.md`
    /// §3.1); `None` when the particle does not turn with it (fixed firing
    /// position, §3.3).
    pub rotation: Option<f32>,
}

/// A frame's current pose (world coordinates of the simulation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnchorPose {
    /// Origin (the barrel pivot).
    pub origin: [f32; 2],
    /// Rotation (rad, clockwise).
    pub rotation: f32,
}

/// `v` turned clockwise by `angle` in the Y-up world.
fn turn_clockwise(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c + v[1] * s, -v[0] * s + v[1] * c]
}

impl ParticleSystem {
    /// Sets the current pose of a frame particles may be attached to.
    pub fn set_anchor(&mut self, anchor: EntityId, pose: AnchorPose) {
        self.anchors.insert(anchor, pose);
    }

    /// Moves every frame that live particles are attached to to its
    /// current pose (`pose`; `None` keeps the last one, e.g. for a removed
    /// turret) and forgets frames no live particle uses.
    pub fn refresh_anchors(&mut self, mut pose: impl FnMut(EntityId) -> Option<AnchorPose>) {
        if self.anchors.is_empty() {
            return;
        }
        let used: HashSet<EntityId> = self
            .live()
            .filter_map(|p| p.attach.map(|a| a.anchor))
            .collect();
        self.anchors.retain(|k, _| used.contains(k));
        for (id, p) in &mut self.anchors {
            if let Some(now) = pose(*id) {
                *p = now;
            }
        }
    }

    /// Where `p` is drawn this frame (world coordinates of the simulation)
    /// and its draw rotation: the interpolated values, mapped to the
    /// current pose of its frame when it is attached to one with a known
    /// pose (`particles.md` §6.2 Abyssal note).
    pub fn placed(&self, p: &Particle, env: &Env) -> ([f32; 2], f32) {
        if let Some(a) = p.attach
            && let Some(now) = self.anchors.get(&a.anchor)
        {
            let rel = [
                p.draw_position[0] - a.origin[0],
                p.draw_position[1] - a.origin[1],
            ];
            let turn = a.rotation.map_or(0.0, |then| now.rotation - then);
            let r = turn_clockwise(rel, turn);
            return (
                [now.origin[0] + r[0], now.origin[1] + r[1]],
                p.draw_rotation + turn,
            );
        }
        let mut pos = p.draw_position;
        if let Some(h) = p.hull.and_then(|h| env.hulls.get(h)) {
            let off = env.offset(h.sub);
            pos = [pos[0] + off[0], pos[1] + off[1]];
        }
        (pos, p.draw_rotation)
    }
}
