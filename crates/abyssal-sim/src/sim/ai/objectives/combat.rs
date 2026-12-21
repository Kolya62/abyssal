// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Combat with held weapons (`AIObjectiveCombat`), reduced to what the
//! weapon systems support: pick the best weapon in the inventory, hold it,
//! follow the enemy and attack (ranged: aim and shoot when in sight within
//! range; melee: swing when close); without a weapon, retreat inside the
//! room.
//!
//! Rules: docs/specs/ai-objectives.md §10.1 (modes, eliminated target),
//! §10.2 (priority 91–100), §10.4 (completion), §10.8 (attack), §10.10
//! (engage follow distances).
//!
//! Not implemented (systems missing): seeking weapons and ammunition
//! (§10.6 step 4, §10.12), reloading, arresting with handcuffs (§10.9),
//! backing off, aim spread and the hold-fire timers.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::goto::{GoTo, GoToTarget};
use super::{aim_at, face, lerp};
use crate::sim::ai::items;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::characters::Character;
use crate::sim::interaction::ItemInteract;

// Matches original behaviour: the default cool-down (§10.1).
const COOLDOWN: f32 = 10.0;

/// Combat modes (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Engage and keep attacking.
    Offensive,
    /// Use weapons but retreat to safety.
    Defensive,
    /// No attacks, flee.
    Retreat,
}

/// Combat state.
#[derive(Debug, Clone, PartialEq)]
pub struct Combat {
    /// The enemy.
    pub enemy: Entity,
    /// Mode.
    pub mode: Mode,
    /// The mode it was created with.
    pub initial: Mode,
    /// Cool-down timer (s, §10.4).
    pub cooldown: f32,
    follow: Option<u64>,
}

impl Combat {
    /// New.
    pub fn new(enemy: Entity, mode: Mode) -> Self {
        Self {
            enemy,
            mode,
            initial: mode,
            cooldown: COOLDOWN,
            follow: None,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.follow = None;
    }

    fn eliminated(world: &World, e: Entity) -> bool {
        world
            .get::<Character>(e)
            .is_none_or(|c| c.removed || !c.alive || c.incapacitated)
    }

    /// Cool-down allowed (§10.1): the initial mode is not offensive, the
    /// mode changed, or the enemy is on the bot's team.
    fn cooldown_allowed(&self, cx: &Cx<'_>) -> bool {
        self.initial != Mode::Offensive
            || self.mode != self.initial
            || crate::sim::info::team_of(cx.world, cx.me())
                == crate::sim::info::team_of(cx.world, self.enemy)
    }

    /// Completed when the enemy is eliminated, or the allowed cool-down ran
    /// out (§10.4).
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        Self::eliminated(cx.world, self.enemy)
            || (self.cooldown_allowed(cx) && self.cooldown <= 0.0)
    }

    /// Priority (§10.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if Self::eliminated(cx.world, self.enemy) {
            return 0.0;
        }
        let Some(p) = items::world_pos(cx.world, self.enemy) else {
            return 0.0;
        };
        let visible = cx
            .world
            .get::<Character>(self.enemy)
            .and_then(|c| c.hull)
            .is_some_and(|h| cx.brain.visible.contains(&h));
        let mut dx = (p[0] - cx.body.world[0]).abs();
        let mut dy = (p[1] - cx.body.world[1]).abs();
        if visible {
            dx /= 2.0;
            dy /= 2.0;
        }
        let d = ((3000.0 - (dx + 5.0 * dy)) / 3000.0).clamp(0.0, 1.0);
        ((91.0 + lerp(0.0, 9.0, (o.devotion / 100.0 + d).clamp(0.0, 1.0))) * o.modifier).min(100.0)
    }

    /// The best weapon in the inventory: (item, ranged, range px).
    fn weapon(world: &World, me: Entity) -> Option<(Entity, bool, f32)> {
        let mut best: Option<(Entity, bool, f32)> = None;
        for i in items::inventory_items(world, me) {
            let Some(ii) = world.get::<ItemInteract>(i) else {
                continue;
            };
            let ranged = ii.components.iter().any(|c| c.name == "rangedweapon");
            let melee = ii.components.iter().any(|c| c.name == "meleeweapon");
            if !ranged && !melee {
                continue;
            }
            let held = items::in_hands(world, me, i);
            let cand = (i, ranged, if ranged { 1000.0 } else { 100.0 });
            match best {
                None => best = Some(cand),
                Some((b, br, _)) => {
                    // Prefer ranged, then what is already held.
                    if (ranged && !br) || (ranged == br && held && !items::in_hands(world, me, b)) {
                        best = Some(cand);
                    }
                }
            }
        }
        best
    }

    /// Act (§10.5).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let Some(target) = items::world_pos(cx.world, self.enemy) else {
            o.completed = true;
            return;
        };
        if self.cooldown_allowed(cx) {
            self.cooldown -= cx.dt;
        }
        // Defensive: use a weapon but keep away (§10.10 "Defensive →
        // retreat").
        if self.mode == Mode::Defensive {
            let push = (cx.body.world[0] - target[0]).signum();
            cx.brain.steering.manual(Vec2::new(push, 0.0));
            if let Some((weapon, ranged, range)) = Self::weapon(cx.world, me)
                && items::in_hands(cx.world, me, weapon)
            {
                let d = (target[0] - cx.body.world[0]).hypot(target[1] - cx.body.world[1]);
                let close = if ranged {
                    d < range
                } else {
                    d < range.max(100.0)
                };
                face(cx.world, me, cx.body.world[0], target[0]);
                aim_at(cx.world, me, target, close);
            }
            return;
        }
        let weapon = if self.mode == Mode::Retreat {
            None
        } else {
            Self::weapon(cx.world, me)
        };
        let Some((weapon, ranged, range)) = weapon else {
            // Retreat inside the room (simple escape, ai-human.md §14.5).
            o.remove_sub(self.follow.take());
            let push = (cx.body.world[0] - target[0]).signum();
            cx.brain.steering.manual(Vec2::new(push, 0.0));
            return;
        };
        if !items::in_hands(cx.world, me, weapon) {
            items::take_and_equip(cx.world, me, weapon, false);
            return;
        }
        // Engage: a repeating follow go-to toward the enemy.
        let enemy = self.enemy;
        let uid = cx.uid();
        o.try_add(&mut self.follow, || {
            let mut g = GoTo::new(GoToTarget::Entity(enemy), range.min(300.0));
            g.repeat = true;
            g.priority = Some(0.0);
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
        let dx = (target[0] - cx.body.world[0]).abs();
        let dy = (target[1] - cx.body.world[1]).abs();
        let spaces = crate::sim::interaction::reach::Spaces::capture(cx.world);
        let from = spaces.to_solver(cx.body.world, cx.body.sub);
        let to = spaces.to_solver(target, cx.body.sub);
        let visible = !crate::sim::ai::nav::blocked(cx.world, from, to, false);
        face(cx.world, me, cx.body.world[0], target[0]);
        let close = if ranged {
            dx.hypot(dy) < range
        } else {
            dx <= range && dy <= range.max(100.0)
        };
        aim_at(cx.world, me, target, visible && close);
    }

    /// Child callbacks.
    pub fn on_child_done(
        &mut self,
        _o: &mut Objective,
        _cx: &mut Cx<'_>,
        child: &Objective,
        _done: bool,
    ) -> bool {
        if Some(child.uid) == self.follow {
            self.follow = None;
        }
        true
    }
}
