// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Combat with held weapons (`AIObjectiveCombat`), reduced to what the
//! weapon systems support: pick the best weapon in the inventory, hold it,
//! follow the enemy and attack (ranged: aim and shoot when in sight within
//! range; melee: swing when close); without a weapon, retreat inside the
//! room. Arrest mode prefers stunners, holds fire with warnings, and
//! handcuffs a knocked-down enemy after confiscating its stolen items.
//!
//! Rules: docs/specs/ai-objectives.md §10.1 (modes, eliminated target),
//! §10.2 (priority 91–100), §10.4 (completion, abandonment), §10.8
//! (attack, hold fire), §10.9 (arrest step), §10.10 (engage follow
//! distances), §10.11 (arrest weapon choice and warnings);
//! docs/specs/ai-human.md §6.3 (abort condition and callbacks).
//!
//! Not implemented (systems missing): seeking weapons and ammunition
//! (§10.6 step 4, §10.12), reloading, backing off, aim spread, spawning
//! handcuffs for guards that have none, the root-level arrest approach of
//! §10.4 (the arrest step runs from the follow instead).

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::get_item::GetItem;
use super::goto::{GoTo, GoToTarget};
use super::{aim_at, face, lerp};
use crate::sim::ai::conduct;
use crate::sim::ai::items;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::characters::Character;
use crate::sim::interaction::ItemInteract;
use abyssal_content::jobs::Team;

// Matches original behaviour: combat constants (§10.1).
const COOLDOWN: f32 = 10.0;
/// Maximum distance to the enemy before abandoning (px).
const MAX_DISTANCE: f32 = 2000.0;
/// Arrest hold-fire time (s).
const ARREST_HOLD_FIRE: f32 = 10.0;
/// Close enough to put on handcuffs (px).
const ARREST_DISTANCE: f32 = 100.0;
/// Base priority of the get-item objective that fetches a stolen item back
/// (ai-human.md §6.7).
const FETCH_PRIORITY: f32 = 10.0;

/// Combat modes (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Engage and keep attacking.
    Offensive,
    /// Use weapons but retreat to safety.
    Defensive,
    /// Stun and handcuff.
    Arrest,
    /// No attacks, flee.
    Retreat,
}

/// When an added combat objective gives up by itself (ai-human.md §6.3
/// "abort condition"), and what follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Abort {
    /// Never.
    #[default]
    Never,
    /// A theft arrest (§6.7): abort once the thief carries no illegitimate
    /// item (unless it was a criminal when the arrest started), then fetch
    /// the stolen item back.
    StolenItem {
        /// The stolen item.
        item: Entity,
        /// The thief was a criminal when the arrest started.
        criminal: bool,
    },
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
    /// Arrest warnings may hold fire (§10.11).
    pub allow_hold_fire: bool,
    /// Speak the arrest warnings.
    pub speak_warnings: bool,
    /// The abort condition (ai-human.md §6.3).
    pub abort: Abort,
    /// Hold-fire timer (s).
    pub hold_fire: f32,
    /// The bot has aimed at the enemy.
    pub has_aimed: bool,
    warnings: (bool, bool),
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
            allow_hold_fire: false,
            speak_warnings: false,
            abort: Abort::Never,
            hold_fire: 0.0,
            has_aimed: false,
            warnings: (false, false),
            follow: None,
        }
    }

    /// Offensive or arrest at creation.
    fn offensive_or_arrest(&self) -> bool {
        matches!(self.initial, Mode::Offensive | Mode::Arrest)
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.follow = None;
    }

    fn eliminated(world: &World, e: Entity) -> bool {
        world.get::<Character>(e).is_none_or(|c| {
            c.removed || !c.alive || c.incapacitated || (handcuffed(world, e) && knocked_down(c))
        })
    }

    /// Cool-down allowed (§10.1, §10.4): a friendly-NPC bot that is not
    /// security, with the enemy in the same friendly outpost; the initial
    /// mode is not offensive or arrest; the mode changed; or the enemy is
    /// on the bot's team.
    fn cooldown_allowed(&self, cx: &Cx<'_>) -> bool {
        let me = cx.me();
        let outpost_rule = crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc
            && !conduct::is_security(cx.world, me)
            && crate::sim::npcs::friendly_outpost_level(cx.world)
            && cx.body.sub.is_some()
            && cx.body.sub == conduct::sub_of(cx.world, self.enemy);
        outpost_rule
            || !self.offensive_or_arrest()
            || self.mode != self.initial
            || crate::sim::info::team_of(cx.world, me)
                == crate::sim::info::team_of(cx.world, self.enemy)
    }

    /// The abort condition holds (§6.3).
    fn should_abort(&self, world: &World) -> bool {
        match self.abort {
            Abort::Never => false,
            Abort::StolenItem { criminal, .. } => {
                !criminal && !crate::sim::ai::theft::carries_illegitimate(world, self.enemy)
            }
        }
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

    /// The best weapon in the inventory: (item, ranged, range px). In
    /// arrest mode a stunner wins (§10.11 "arresting: stunners × 5").
    fn weapon(world: &World, me: Entity, arrest: bool) -> Option<(Entity, bool, f32)> {
        if arrest {
            let stunner = items::inventory_items(world, me).into_iter().find_map(|i| {
                let ii = world.get::<ItemInteract>(i)?;
                let ranged = ii.components.iter().any(|c| c.name == "rangedweapon");
                let melee = ii.components.iter().any(|c| c.name == "meleeweapon");
                ((ranged || melee) && items::has_tag(world, i, "stunner")).then_some((
                    i,
                    ranged,
                    if ranged { 1000.0 } else { 100.0 },
                ))
            });
            if stunner.is_some() {
                return stunner;
            }
        }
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
        // The abort condition and its callback (ai-human.md §6.3, §6.7).
        if self.should_abort(cx.world) {
            o.abandon = true;
            if let Abort::StolenItem { item, .. } = self.abort
                && cx.world.get::<ItemInteract>(item).is_some()
                && !items::owns(cx.world, me, item)
            {
                let uid = cx.uid();
                let mut fetch = Objective::new(
                    uid,
                    "getitem",
                    Kind::GetItem(Box::new(GetItem::specific(item, false))),
                );
                fetch.base_priority = FETCH_PRIORITY;
                cx.brain.follow_ups.push(fetch);
            }
            return;
        }
        // Abandonment (§10.4): the enemy outside while the bot is inside,
        // or too far away.
        let enemy_sub = conduct::sub_of(cx.world, self.enemy);
        let d = (target[0] - cx.body.world[0]).hypot(target[1] - cx.body.world[1]);
        if (cx.body.sub.is_some() && enemy_sub.is_none()) || d > MAX_DISTANCE {
            if crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc
                && self.offensive_or_arrest()
            {
                conduct::mark_criminal(cx.world, self.enemy);
            }
            o.abandon = true;
            return;
        }
        if self.cooldown_allowed(cx) {
            self.cooldown -= cx.dt;
        }
        // Defensive: use a weapon but keep away (§10.10 "Defensive →
        // retreat").
        if self.mode == Mode::Defensive {
            let push = (cx.body.world[0] - target[0]).signum();
            cx.brain.steering.manual(Vec2::new(push, 0.0));
            if let Some((weapon, ranged, range)) = Self::weapon(cx.world, me, false)
                && items::in_hands(cx.world, me, weapon)
            {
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
        let arrest = self.mode == Mode::Arrest;
        // Arrest step (§10.9): the enemy is down and within reach.
        let enemy_down = cx
            .world
            .get::<Character>(self.enemy)
            .is_some_and(knocked_down);
        if arrest && enemy_down {
            if d <= ARREST_DISTANCE {
                if arrest_step(cx, self.enemy) {
                    o.completed = true;
                }
                return;
            }
            // Approach to within the arrest distance.
            let enemy = self.enemy;
            let uid = cx.uid();
            o.try_add(&mut self.follow, || {
                let mut g = GoTo::new(GoToTarget::Entity(enemy), ARREST_DISTANCE * 0.5);
                g.repeat = true;
                g.priority = Some(0.0);
                Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
            });
            return;
        }
        let weapon = if self.mode == Mode::Retreat {
            None
        } else {
            Self::weapon(cx.world, me, arrest)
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
        // Arrest hold-fire and warnings (§10.11).
        if arrest && self.allow_hold_fire {
            if !self.has_aimed && self.hold_fire <= 0.0 {
                self.hold_fire = ARREST_HOLD_FIRE * cx.rand(0.9, 1.1);
            } else if self.speak_warnings && friendly_guard(cx.world, me) {
                if !self.warnings.1 && self.hold_fire < ARREST_HOLD_FIRE * 0.3 {
                    cx.say("dialogarrest.lastwarning", &[], 0.0, 0.0);
                    self.warnings.1 = true;
                } else if !self.warnings.0 && self.hold_fire < ARREST_HOLD_FIRE * 0.8 {
                    cx.say("dialogarrest.firstwarning", &[], 0.0, 0.0);
                    self.warnings.0 = true;
                }
            }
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
        if visible {
            self.has_aimed = true;
        }
        // Holding fire: aim only (§10.8 step 3).
        if self.hold_fire > 0.0 {
            self.hold_fire -= cx.dt;
            aim_at(cx.world, me, target, false);
            return;
        }
        // A friendly NPC opening fire in offensive or arrest mode marks
        // the enemy a criminal (§10.4 deselection rule, applied when the
        // attack starts).
        if visible
            && close
            && self.offensive_or_arrest()
            && crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc
        {
            conduct::mark_criminal(cx.world, self.enemy);
        }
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

/// Knocked down: stunned or incapacitated.
fn knocked_down(c: &Character) -> bool {
    c.stun > 0.0 || c.incapacitated
}

/// Handcuffed: holds a hand-locking item.
pub fn handcuffed(world: &World, e: Entity) -> bool {
    items::held(world, e)
        .into_iter()
        .any(|i| items::has_tag(world, i, "handlocker"))
}

/// A friendly-NPC security officer (arrest warnings, §10.11).
fn friendly_guard(world: &World, e: Entity) -> bool {
    crate::sim::info::team_of(world, e) == Team::FriendlyNpc && conduct::is_security(world, e)
}

/// The arrest step (§10.9). Returns true when the arrest is over.
fn arrest_step(cx: &mut Cx<'_>, enemy: Entity) -> bool {
    let me = cx.me();
    if crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc {
        // Confiscate stolen items (and weapons of an offensive enemy).
        let offensive = conduct::acting_offensively(cx.world, enemy);
        for item in items::inventory_items(cx.world, enemy) {
            let stolen = crate::sim::ai::theft::illegitimate_for(cx.world, enemy, item);
            let weapon = offensive
                && (items::has_tag(cx.world, item, "weapon")
                    || items::has_tag(cx.world, item, "poison")
                    || cx.world.get::<ItemInteract>(item).is_some_and(|ii| {
                        ii.components
                            .iter()
                            .any(|c| c.name == "rangedweapon" || c.name == "meleeweapon")
                    }));
            if stolen || weapon {
                items::drop_item(cx.world, enemy, item);
                super::get_item::put_any(cx.world, me, item);
            }
        }
    }
    let cuffs = items::find_in_inventory(cx.world, enemy, &["handlocker"])
        .or_else(|| items::find_in_inventory(cx.world, me, &["handlocker"]));
    let conscious = cx
        .world
        .get::<Character>(enemy)
        .is_some_and(|c| c.alive && !c.incapacitated);
    if let Some(cuffs) = cuffs
        && conscious
        && !handcuffed(cx.world, enemy)
    {
        if super::get_item::wear(cx.world, enemy, cuffs) {
            cx.say("DialogTargetArrested", &[], 3.0, 30.0);
        } else if !super::get_item::put_any(cx.world, me, cuffs) {
            items::drop_item(cx.world, me, cuffs);
        }
    }
    true
}
