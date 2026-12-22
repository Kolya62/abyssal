// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Escaping from handcuffs: prisoners and unmasked terrorists work on their
//! cuffs while nobody of the player's team looks.
//!
//! Rules: docs/specs/ai-objectives.md §16.

use abyssal_content::jobs::Team;

use super::super::items;
use super::super::objective::Cx;
use crate::sim::characters::Character;

// Matches original behaviour: the escape's numbers (ai-objectives.md §16).
const PRIORITY: f32 = 59.0;
const FIRST_WAIT: f32 = 60.0;
const INTERVAL: f32 = 7.5;
const CHECK_INTERVAL: f32 = 4.0;
const NEEDED_PROGRESS: i32 = 15;
/// The team change of an escaped prisoner.
pub const TEAM_CHANGE: &str = "escape";

/// Escape state.
#[derive(Debug, Clone, PartialEq)]
pub struct Escape {
    switch_teams: bool,
    timer: f32,
    check_timer: f32,
    progress: i32,
    watched: bool,
}

impl Escape {
    /// `switch_teams`: leave the team while uncuffed. `instantly`: do not
    /// give the crew the first minute.
    pub fn new(switch_teams: bool, instantly: bool) -> Self {
        Self {
            switch_teams,
            timer: if instantly { INTERVAL } else { FIRST_WAIT },
            check_timer: 0.0,
            progress: 0,
            watched: false,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.progress = 0;
    }

    fn cuffed(cx: &Cx<'_>) -> bool {
        cx.world
            .get::<crate::sim::characters::Ragdoll>(cx.me())
            .is_some_and(crate::sim::characters::Ragdoll::hands_locked)
    }

    /// Only a cuffed bot nobody watches works on it.
    pub fn priority(&self, cx: &Cx<'_>) -> f32 {
        if !self.watched && Self::cuffed(cx) {
            PRIORITY
        } else {
            0.0
        }
    }

    /// The periodic look around, and the team change.
    pub fn update(&mut self, cx: &mut Cx<'_>) {
        self.check_timer -= cx.dt;
        if self.check_timer > 0.0 {
            return;
        }
        let me = cx.me();
        if self.switch_teams {
            if Self::cuffed(cx) {
                crate::sim::missions::remove_team_change(cx.world, me, TEAM_CHANGE);
            } else {
                crate::sim::missions::add_team_change(cx.world, me, TEAM_CHANGE, Team::None);
            }
        }
        let visible = &cx.brain.visible;
        self.watched = cx
            .world
            .get_resource::<crate::sim::EntityOrder>()
            .is_some_and(|o| {
                o.characters.iter().any(|&c| {
                    cx.world.get::<Character>(c).is_some_and(|ch| {
                        ch.alive
                            && !ch.removed
                            && !ch.incapacitated
                            && ch.enabled
                            && ch.hull.is_some_and(|h| visible.contains(&h))
                    }) && crate::sim::info::team_of(cx.world, c) == Team::Team1
                })
            });
        if self.watched {
            self.progress = 0;
        }
        self.check_timer = CHECK_INTERVAL * cx.rand(0.75, 1.25);
    }

    /// Works on the cuffs.
    pub fn act(&mut self, cx: &mut Cx<'_>) {
        cx.brain.steering.reset();
        self.timer -= cx.dt;
        if self.timer > 0.0 {
            return;
        }
        self.progress += {
            let mut rng = cx.world.resource_mut::<crate::sim::Unsynced>();
            abyssal_core::random::range_i32(&mut rng.0, 2, 5)
        };
        if self.progress > NEEDED_PROGRESS {
            let me = cx.me();
            for item in items::held(cx.world, me) {
                if items::has_tag(cx.world, item, "handlocker") {
                    items::drop_item(cx.world, me, item);
                }
            }
        }
        self.timer = INTERVAL * cx.rand(0.75, 1.25);
    }
}
