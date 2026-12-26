// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A character in the hands of the character editor: nothing hurts it, it
//! shows the movement that is being edited, and its animations can be
//! exchanged while it moves.
//! Rules: `docs/specs/character-editor/01-screen.md` §3.

use abyssal_content::characters::{AnimationParams, AnimationType};
use abyssal_physics::Vec2;

use super::anim::MovementInput;
use super::{Builds, DISPLAY_TO_SIM};
use crate::EntityId;
use crate::sim::Simulation;

impl Simulation {
    /// The player moves the character from now on, and nothing hurts it. Its body is built of the content as it is now,
    /// so this comes after [`Self::forget_ragdolls`] and a spawn.
    pub fn study_character(&mut self, id: EntityId) -> bool {
        if let Some(health) = self.character_health_mut(id) {
            health.god_mode = true;
            health.needs_air = false;
        }
        self.set_character_input(id, Some(MovementInput::default()))
    }

    /// Bodies built from now on take their measures from the content anew.
    pub fn forget_ragdolls(&mut self) {
        self.world_mut().insert_resource(Builds::default());
    }

    /// The movement a character shows whatever it does (§3.3): on a floor and dry, or swimming.
    pub fn show_movement(&mut self, id: EntityId, kind: AnimationType) -> bool {
        self.with_character(id, |_, _, rd| {
            rd.anim.forced = Some(kind);
            rd.force_standing = kind.is_grounded();
        })
        .is_some()
    }

    /// Exchanges the values of an animation; the character has them from the next tick on.
    pub fn set_animation(&mut self, id: EntityId, params: AnimationParams) -> bool {
        self.with_character(id, |_, _, rd| {
            let slot = match params.requested {
                AnimationType::Walk => &mut rd.anim.walk,
                AnimationType::Run => &mut rd.anim.run,
                AnimationType::Crouch => &mut rd.anim.crouch,
                AnimationType::SwimSlow => &mut rd.anim.swim_slow,
                AnimationType::SwimFast => &mut rd.anim.swim_fast,
                AnimationType::NotDefined => return false,
            };
            *slot = Some(params);
            true
        })
        .unwrap_or(false)
    }

    /// Moves a character by so many pixels without stopping it or showing a jump.
    pub fn shift_character(&mut self, id: EntityId, by: [f32; 2]) -> bool {
        let by = Vec2::new(by[0] * DISPLAY_TO_SIM, by[1] * DISPLAY_TO_SIM);
        self.with_character(id, |cx, _, rd| rd.shift(cx.solver, by))
            .is_some()
    }
}
