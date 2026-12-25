// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Combat with held weapons (`AIObjectiveCombat`): choose the best weapon,
//! load it or fetch rounds and better weapons, attack without hitting
//! friends, engage, back off or retreat. Arrest mode prefers stunners,
//! holds fire with warnings, and handcuffs a knocked-down enemy after
//! confiscating its stolen items.
//!
//! Rules: docs/specs/ai-objectives.md §10; docs/specs/ai-human.md §6.3
//! (abort condition and callbacks). What the bot knows of weapons is in
//! [`crate::sim::ai::arms`].
//!
//! Not implemented: the root-level arrest approach of §10.4 (the arrest
//! step runs from the follow instead), the path back of outpost guards
//! (§10.4).

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::get_item::{GetItem, ItemPriority};
use super::goto::{GoTo, GoToTarget};
use super::safety::{Choice, FindSafety};
use super::{aim_at, face, lerp};
use crate::sim::ai::arms::{self, Arm, ArmKind, Load, Situation};
use crate::sim::ai::conduct;
use crate::sim::ai::items;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::characters::Character;
use crate::sim::interaction::ItemInteract;
use crate::sim::water::HullState;
use abyssal_content::jobs::Team;

// Matches original behaviour: combat constants (§10.1).
const COOLDOWN: f32 = 10.0;
/// Maximum distance to the enemy before abandoning (px).
const MAX_DISTANCE: f32 = 2000.0;
/// Arrest hold-fire time (s).
const ARREST_HOLD_FIRE: f32 = 10.0;
/// Close enough to put on handcuffs (px).
const ARREST_DISTANCE: f32 = 100.0;
/// The bot looks at its weapons this often (s).
const CHECK_WEAPONS: f32 = 1.0;
const FORGET_IGNORED: f32 = 10.0;
/// Close to the enemy (px): no more fetching, keep your distance.
const CLOSE: f32 = 300.0;
const MELEE_DISTANCE: f32 = 125.0;
/// Closer than this (px) a melee weapon is better than any gun.
const TOO_CLOSE: f32 = 100.0;
const FLOOR_HEIGHT: f32 = 100.0;
const SEE_INTERVAL: f32 = 0.2;
const STAND_UP: f32 = 5.0;
/// A target this much lower lies on the floor (px); going down to it takes
/// this long (s).
const LYING: f32 = 25.0;
const CROUCH_TIME: f32 = 0.25;
const RANGED_DISTANCE: f32 = 1000.0;
const LOOK_AHEAD: f32 = 5.0;
/// Room edge a bot does not back into (px).
const EDGE: f32 = 50.0;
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
    /// A fit of an unstable escortee (`ai-human.md` §17.1): abort when it is
    /// over.
    Calm,
    /// An arrest after a search (`ai-objectives.md` §17.6): abort once a
    /// thief that is no known criminal carries nothing illegitimate.
    EmptyPockets {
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
    /// The chosen weapon.
    pub weapon: Option<Arm>,
    /// A good ranged weapon it carries (§10.11).
    good_ranged: Option<Arm>,
    /// Weapon components nothing could be loaded into.
    ignored: Vec<(Entity, usize)>,
    ignore_timer: f32,
    check_timer: f32,
    /// Time to get on target (s).
    pub aim_timer: f32,
    /// Time between melee strikes (s).
    reload_timer: f32,
    /// Phase of the aim sway; `None` before the first aim.
    sway: Option<f32>,
    hold_aim: f32,
    see_timer: f32,
    sees: bool,
    /// A friend stands in the line of fire.
    pub blocked: bool,
    blocked_timer: f32,
    /// How long it has been down to reach somebody who lies (s).
    crouched: f32,
    blocked_distance: f32,
    moving: bool,
    follow: Option<u64>,
    seek_ammo: Option<u64>,
    seek_weapon: Option<u64>,
    retreat: Option<u64>,
    /// Where a retreat leads.
    shelter: Option<Entity>,
    shelter_timer: f32,
    search: FindSafety,
    /// The go-to order the bot keeps to while it fights.
    order: Option<Box<GoTo>>,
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
            weapon: None,
            good_ranged: None,
            ignored: Vec::new(),
            ignore_timer: FORGET_IGNORED,
            check_timer: 0.0,
            aim_timer: 0.0,
            reload_timer: 0.0,
            sway: None,
            hold_aim: 0.0,
            see_timer: 0.0,
            sees: false,
            blocked: false,
            blocked_timer: 0.0,
            crouched: 0.0,
            blocked_distance: 0.0,
            moving: false,
            follow: None,
            seek_ammo: None,
            seek_weapon: None,
            retreat: None,
            shelter: None,
            shelter_timer: 0.0,
            search: FindSafety::new(),
            order: None,
        }
    }

    /// Offensive or arrest at creation.
    fn offensive_or_arrest(&self) -> bool {
        matches!(self.initial, Mode::Offensive | Mode::Arrest)
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.follow = None;
        self.seek_ammo = None;
        self.seek_weapon = None;
        self.retreat = None;
        self.shelter = None;
    }

    fn eliminated(world: &World, me: Entity, e: Entity) -> bool {
        world.get::<Character>(e).is_none_or(|c| {
            c.removed
                || !c.alive
                || c.incapacitated
                || (!conduct::is_instigator(world, me) && handcuffed(world, e) && knocked_down(c))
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
    fn should_abort(&self, world: &World, me: Entity) -> bool {
        match self.abort {
            Abort::Never => false,
            Abort::Calm => crate::sim::ai::mind::calm(world, me),
            Abort::StolenItem { criminal, .. } | Abort::EmptyPockets { criminal } => {
                !criminal && !crate::sim::ai::theft::carries_illegitimate(world, self.enemy)
            }
        }
    }

    /// Completed when the enemy is eliminated, or the allowed cool-down ran
    /// out (§10.4).
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        Self::eliminated(cx.world, cx.me(), self.enemy)
            || (self.cooldown_allowed(cx) && self.cooldown <= 0.0)
    }

    /// Priority (§10.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if Self::eliminated(cx.world, cx.me(), self.enemy) {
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

    /// Act (§10.5).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let me = cx.me();
        let Some(target) = items::world_pos(cx.world, self.enemy) else {
            o.completed = true;
            return;
        };
        // The abort condition and its callback (ai-human.md §6.3, §6.7).
        if self.should_abort(cx.world, cx.me()) {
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
        self.timers(cx);
        for h in [
            &mut self.follow,
            &mut self.seek_ammo,
            &mut self.seek_weapon,
            &mut self.retreat,
        ] {
            if h.is_some_and(|u| !o.has_sub(u)) {
                *h = None;
            }
        }
        // Arrest step (§10.9): the enemy is down and within reach.
        let enemy_down = cx
            .world
            .get::<Character>(self.enemy)
            .is_some_and(knocked_down);
        if self.mode == Mode::Arrest && enemy_down {
            self.arrest(o, cx, d);
            return;
        }
        if self.seek_ammo.is_some() || self.seek_weapon.is_some() {
            return;
        }
        if self.mode != Mode::Retreat && self.arm(o, cx) {
            self.operate(cx, target);
        }
        self.moving = false;
        if self.seek_ammo.is_none() && self.seek_weapon.is_none() {
            self.step(o, cx, target);
        }
    }

    fn timers(&mut self, cx: &mut Cx<'_>) {
        let dt = cx.dt;
        self.check_timer -= dt;
        self.reload_timer -= dt;
        self.ignore_timer -= dt;
        if self.ignore_timer <= 0.0 {
            self.ignored.clear();
            self.ignore_timer = FORGET_IGNORED;
        }
        self.blocked_timer -= dt;
        if self.blocked_timer <= 0.0 {
            self.blocked = false;
        }
        // Keeping the aim after a shot reels a harpoon in (§10.5 step 2).
        if self.hold_aim > 0.0 {
            self.hold_aim -= dt;
            if let Some(mut st) = cx
                .world
                .get_mut::<crate::sim::interaction::Interactor>(cx.body.e)
            {
                st.input.aim.held = true;
            }
        } else if let Some(w) = &self.weapon
            && cx
                .world
                .get::<crate::sim::characters::Ragdoll>(cx.body.e)
                .is_some_and(|rd| rd.anim.hand.rope)
        {
            crate::sim::ropes::holdable_check(cx.world, w.item, false, false);
        }
    }

    fn aim_within(&mut self, seconds: f32) {
        self.aim_timer = self.aim_timer.max(seconds);
    }

    /// Close to the enemy (§10.1): on another floor never, in the next room
    /// by the horizontal distance.
    fn close_to(&self, cx: &Cx<'_>, margin: f32) -> bool {
        let Some(p) = items::world_pos(cx.world, self.enemy) else {
            return false;
        };
        let dx = (p[0] - cx.body.world[0]).abs();
        let dy = (p[1] - cx.body.world[1]).abs();
        let hull = cx.world.get::<Character>(self.enemy).and_then(|c| c.hull);
        if cx.body.hull.is_some() && hull != cx.body.hull {
            if dy > FLOOR_HEIGHT {
                return false;
            }
            if hull.is_some_and(|h| cx.brain.visible.contains(&h)) {
                return dx < margin;
            }
        }
        dx.hypot(dy) < margin
    }

    fn enemy_in_sight(&self, cx: &Cx<'_>) -> bool {
        cx.world
            .get::<Character>(self.enemy)
            .and_then(|c| c.hull)
            .is_some_and(|h| cx.brain.visible.contains(&h))
    }

    fn situation(&self, cx: &Cx<'_>, seek_ammo: bool) -> Situation {
        let latched = crate::sim::ai::enemy::latch::latched_to(cx.world, self.enemy, cx.me());
        let prefer_melee = latched || self.close_to(cx, TOO_CLOSE);
        Situation {
            me: cx.me(),
            enemy: self.enemy,
            mode: self.mode,
            in_water: cx.body.in_water,
            prefer_melee,
            seek_ammo: seek_ammo && !prefer_melee && !self.close_to(cx, CLOSE),
            armed: self
                .weapon
                .as_ref()
                .is_some_and(|w| items::in_hands(cx.world, cx.me(), w.item)),
        }
    }

    /// The best weapon among `list` (§10.11), with the arrest's hold-fire
    /// time and warnings.
    fn pick(&mut self, cx: &mut Cx<'_>, list: &[Arm]) -> Option<Arm> {
        let s = self.situation(cx, true);
        let (best, good) = arms::choose(cx.world, &s, list);
        self.good_ranged = good;
        let best = best?;
        if self.mode == Mode::Arrest && self.allow_hold_fire {
            if !self.has_aimed && self.hold_fire <= 0.0 {
                self.hold_fire = ARREST_HOLD_FIRE * cx.rand(0.9, 1.1);
            } else if self.speak_warnings && friendly_guard(cx.world, cx.me()) {
                if !self.warnings.1 && self.hold_fire < ARREST_HOLD_FIRE * 0.3 {
                    cx.say("dialogarrest.lastwarning", &[], 0.0, 0.0);
                    self.warnings.1 = true;
                } else if !self.warnings.0 && self.hold_fire < ARREST_HOLD_FIRE * 0.8 {
                    cx.say("dialogarrest.firstwarning", &[], 0.0, 0.0);
                    self.warnings.0 = true;
                }
            }
        }
        Some(best)
    }

    /// May look for weapons and rounds elsewhere (§10.6).
    fn may_seek(&self, cx: &Cx<'_>) -> bool {
        let me = cx.me();
        if conduct::is_hostile_escortee(cx.world, me) {
            return true;
        }
        let team = crate::sim::info::team_of(cx.world, me);
        let home = cx.body.sub.is_none_or(|s| {
            crate::sim::ai::hulls::teams_friendly(team, conduct::sub_team(cx.world, s))
        });
        home && self.offensive_or_arrest()
            && !conduct::is_instigator(cx.world, me)
            && cx.orders.goto.is_none()
    }

    /// Loads the chosen weapon; with `seek` it may send the bot for rounds
    /// (§10.12). True when it is ready.
    fn load(&mut self, o: &mut Objective, cx: &mut Cx<'_>, arm: &Arm, seek: bool) -> bool {
        match arms::reload(cx.world, cx.me(), arm) {
            Load::Ready(loaded) => {
                if loaded {
                    self.set_reload_time(cx, arm);
                }
                true
            }
            Load::Needs(rounds) if seek && self.offensive_or_arrest() => {
                self.fetch_rounds(o, cx, arm, &rounds);
                false
            }
            Load::Needs(_) | Load::Failed => false,
        }
    }

    fn fetch_rounds(&mut self, o: &mut Objective, cx: &mut Cx<'_>, arm: &Arm, rounds: &[String]) {
        for uid in [&mut self.retreat, &mut self.seek_weapon, &mut self.follow] {
            o.remove_sub(uid.take());
        }
        self.shelter = None;
        let tags: Vec<&str> = rounds.iter().map(String::as_str).collect();
        let mut g = GetItem::tags(&tags, false);
        g.contain_into = Some(arm.item);
        g.whole_stack = true;
        g.spawn_if_missing = spawns(cx.world, cx.me(), rounds);
        let uid = cx.uid();
        self.seek_ammo = Some(o.add_sub(
            Objective::new(uid, "contain item", Kind::GetItem(Box::new(g))),
            false,
        ));
    }

    /// Chooses and loads a weapon (§10.6); true with one ready to use.
    fn arm(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        let me = cx.me();
        if cx.body.hands_disabled {
            self.weapon = None;
            o.remove_sub(self.seek_ammo.take());
            return false;
        }
        let before = self.weapon.clone();
        if self.check_timer < 0.0 || before.is_none() {
            self.check_timer = CHECK_WEAPONS;
            let may_seek = self.may_seek(cx);
            let mut list = arms::carried(cx.world, me, &self.ignored);
            self.weapon = None;
            while let Some(arm) = self.pick(cx, &list) {
                let seek = (may_seek || spawns(cx.world, me, &arm.def.needs.concat()))
                    && (self.mode == Mode::Arrest || !self.close_to(cx, CLOSE));
                self.weapon = Some(arm.clone());
                if arm.ready(cx.world) || self.load(o, cx, &arm, seek) {
                    break;
                }
                if self.seek_ammo.is_some() {
                    return false;
                }
                list.retain(|a| a.item != arm.item);
                self.weapon = None;
            }
            if self.weapon.is_none() && !may_seek {
                self.no_weapons(cx);
            } else if may_seek {
                let poor = self
                    .weapon
                    .as_ref()
                    .is_none_or(|w| w.def.priority < arms::GOOD && !self.close_to(cx, CLOSE));
                if poor {
                    self.fetch_weapon(o, cx);
                }
            }
        } else if let Some(arm) = before.clone() {
            let kept = items::owns(cx.world, me, arm.item)
                && (arm.ready(cx.world) || self.load(o, cx, &arm, false));
            if !kept {
                self.weapon = None;
                // Look at the other weapons in the next update.
                self.check_timer = -1.0;
            }
        }
        if let Some(w) = &self.weapon
            && before.as_ref() != Some(w)
            && matches!(w.def.kind, ArmKind::Ranged | ArmKind::Tool)
        {
            self.aim_within(0.5);
        }
        self.weapon.is_some()
    }

    /// Out of weapons: a word about it, then only retreat is left.
    fn no_weapons(&mut self, cx: &mut Cx<'_>) {
        let team = crate::sim::info::team_of(cx.world, cx.me());
        let home = cx
            .body
            .sub
            .is_some_and(|s| conduct::sub_team(cx.world, s) == team);
        if !home && crate::sim::pvp::plays(cx.world, team) {
            cx.say("dialogcombatnoweapons", &[], 0.0, 30.0);
        }
        self.mode = Mode::Retreat;
    }

    /// Looks for a better weapon in the submarine (§10.6 step 4).
    fn fetch_weapon(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        for uid in [&mut self.retreat, &mut self.follow] {
            o.remove_sub(uid.take());
        }
        let mut g = GetItem::tags(&["weapon"], true);
        g.new_items_only = true;
        g.item_priority = ItemPriority::Weapon {
            enemy: self.enemy,
            mode: self.mode,
            than: self.weapon.as_ref().map(|w| w.item),
            range: conduct::fight_stats(cx.world, cx.me()).find_weapons_range,
        };
        g.give_up_near = Some((self.enemy, CLOSE / 2.0));
        let uid = cx.uid();
        self.seek_weapon = Some(o.add_sub(
            Objective::new(uid, "get item", Kind::GetItem(Box::new(g))),
            false,
        ));
    }

    /// Takes the weapon in hand and attacks (§10.7).
    fn operate(&mut self, cx: &mut Cx<'_>, target: [f32; 2]) {
        if self.moving && cx.body.climbing {
            return;
        }
        let Some(arm) = self.weapon.clone() else {
            return;
        };
        let me = cx.me();
        if !items::in_hands(cx.world, me, arm.item) {
            if items::take_and_equip(cx.world, me, arm.item, false)
                && items::in_hands(cx.world, me, arm.item)
            {
                let speed = conduct::fight_stats(cx.world, me).aim_speed;
                let t = cx.rand(0.2, 0.4) / speed;
                self.aim_within(t);
                self.set_reload_time(cx, &arm);
            } else {
                self.weapon = None;
                self.no_weapons(cx);
            }
            return;
        }
        self.attack(cx, &arm, target);
    }

    /// Reload time of the weapon with the bot's speed (§10.13).
    fn set_reload_time(&mut self, cx: &mut Cx<'_>, arm: &Arm) {
        let r = match arm.def.kind {
            ArmKind::Melee => arm.def.reload,
            ArmKind::Ranged if !arm.def.hold_trigger => arm.def.reload,
            _ => 0.0,
        };
        let speed = conduct::fight_stats(cx.world, cx.me()).aim_speed;
        self.reload_timer = r.max(r * cx.rand(1.0, 1.25) / speed);
    }

    /// Aims and shoots or strikes (§10.8).
    fn attack(&mut self, cx: &mut Cx<'_>, arm: &Arm, target: [f32; 2]) {
        let me = cx.me();
        let stats = conduct::fight_stats(cx.world, me);
        let (dx, dy) = (
            (target[0] - cx.body.world[0]).abs(),
            (target[1] - cx.body.world[1]).abs(),
        );
        let d = dx.hypot(dy);
        let mut aim = target;
        if stats.aim_accuracy < 1.0 {
            // The hand is not steady: up and down, more with distance.
            let phase = match self.sway {
                Some(p) => p + cx.dt * cx.rand(0.01, 1.0),
                None => cx.rand(-10.0, 10.0),
            };
            self.sway = Some(phase);
            let shake = cx.rand(0.95, 1.05);
            let amount = (1.0 - stats.aim_accuracy) * cx.rand(300.0, 500.0);
            let far = (d * d / (RANGED_DISTANCE * RANGED_DISTANCE)).clamp(0.0, 1.0);
            aim[1] += (phase * shake).sin() * amount * far;
        }
        self.see_timer -= cx.dt;
        if self.see_timer <= 0.0 {
            self.sees = conduct::sees(cx.world, me, self.enemy);
            self.see_timer = SEE_INTERVAL;
        }
        if !self.sees {
            let t = cx.rand(0.2, 0.4) / stats.aim_speed;
            self.aim_within(t);
            return;
        }
        aim_at(cx.world, me, aim, false);
        self.has_aimed = true;
        if self.allow_hold_fire && self.hold_fire > 0.0 {
            self.hold_fire -= cx.dt;
            return;
        }
        // A friendly NPC opening fire in offensive or arrest mode marks the
        // enemy a criminal (§10.4 deselection rule, applied when the attack
        // starts).
        if self.offensive_or_arrest()
            && crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc
        {
            conduct::mark_criminal(cx.world, self.enemy);
        }
        if arm.def.kind == ArmKind::Melee {
            let range = arm.def.range;
            let close = if cx.body.in_water {
                d <= range
            } else {
                dx <= range && dy <= range.max(100.0)
            };
            // Somebody who lies on the floor is reached by crouching, which
            // takes a moment.
            let low = close && !cx.body.in_water && target[1] < cx.body.world[1] && dy > LYING;
            let close = close && (!low || self.crouched >= CROUCH_TIME);
            if low {
                cx.brain.crouch = true;
                self.crouched += cx.dt;
            } else {
                self.crouched = 0.0;
            }
            if self.reload_timer > 0.0 {
                return;
            }
            if self.aim_timer > 0.0 {
                self.aim_timer -= cx.dt;
            } else if close {
                self.fire(cx, arm, aim);
                cx.brain.steering.reset();
            } else if (target[0] - cx.body.world[0]) * cx.body.dir <= 0.0 {
                let t = cx.rand(1.0, 1.5) / stats.aim_speed;
                self.aim_within(t);
            }
            return;
        }
        if self.aim_timer > 0.0 {
            self.aim_timer -= cx.dt;
            return;
        }
        if arm.def.kind == ArmKind::Tool && d > arm.def.range {
            return;
        }
        let Some((from, angle)) = crate::sim::weapons::hold::pointing(cx.world, me, arm.item)
        else {
            return;
        };
        let to = [target[0] - from[0], target[1] - from[1]];
        let off = (angle.cos() * to[0] + angle.sin() * to[1]) / to[0].hypot(to[1]).max(1.0);
        let allowed =
            std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_2 * (1.0 - stats.aim_accuracy);
        if off.clamp(-1.0, 1.0).acos() >= allowed {
            return;
        }
        // Not through a friend.
        let friend = crate::sim::ai::rays::characters_between(cx.world, from, target, cx.body.sub)
            .into_iter()
            .any(|c| {
                c != me && c != self.enemy && crate::sim::ai::hulls::friendly(cx.world, me, c)
            });
        if friend {
            self.blocked = true;
            self.blocked_timer = STAND_UP;
            return;
        }
        self.fire(cx, arm, aim);
    }

    fn fire(&mut self, cx: &mut Cx<'_>, arm: &Arm, aim: [f32; 2]) {
        aim_at(cx.world, cx.me(), aim, true);
        // Low, so that others can shoot over it; upright for a while after
        // a friend stood in the way.
        if arm.def.kind != ArmKind::Melee
            && !self.moving
            && !cx.body.in_water
            && self.blocked_timer <= 0.0
        {
            cx.brain.crouch = true;
        }
        if arm.def.kind == ArmKind::Ranged {
            self.hold_aim = self.hold_aim.max(arm.def.hold_aim);
        }
        self.set_reload_time(cx, arm);
    }

    /// Where to go (§10.10).
    fn step(&mut self, o: &mut Objective, cx: &mut Cx<'_>, target: [f32; 2]) {
        if self.mode == Mode::Retreat {
            self.flee(o, cx, target);
            return;
        }
        let team = crate::sim::info::team_of(cx.world, cx.me());
        let crew = matches!(team, Team::Team1 | Team::Team2);
        let enemy_player = cx
            .world
            .get::<Character>(self.enemy)
            .is_some_and(|c| c.input.is_some());
        if crew
            && !enemy_player
            && let Some(order) = cx.orders.goto.clone()
        {
            let melee = self
                .weapon
                .as_ref()
                .is_some_and(|w| w.def.kind == ArmKind::Melee);
            if order.wait && melee && self.close_to(cx, CLOSE) {
                self.engage(o, cx, target);
            } else {
                self.keep_order(o, cx, *order, target);
            }
            return;
        }
        match self.mode {
            Mode::Defensive => self.flee(o, cx, target),
            Mode::Offensive if self.should_back_off(cx) => match self.back_off(cx) {
                Some(v) => {
                    o.remove_sub(self.follow.take());
                    self.moving = true;
                    if !self.close_to(cx, MELEE_DISTANCE) {
                        o.force_walk = true;
                    }
                    self.watch(cx, target);
                    super::swim::release_secondary(cx.world, cx.me());
                    cx.brain.steering.manual(v);
                }
                None => self.engage(o, cx, target),
            },
            _ => self.engage(o, cx, target),
        }
    }

    /// Faces the enemy whatever the movement.
    fn watch(&self, cx: &mut Cx<'_>, target: [f32; 2]) {
        face(cx.world, cx.me(), cx.body.world[0], target[0]);
        cx.brain.keep_facing = true;
    }

    /// Ordered to follow or wait: keeps to the order while it shoots.
    fn keep_order(&mut self, o: &mut Objective, cx: &mut Cx<'_>, order: GoTo, target: [f32; 2]) {
        // The order's own objective rests meanwhile; this copy keeps its
        // timers between updates.
        let mut g = match self.order.take() {
            Some(g) if g.target == order.target => g,
            _ => Box::new(order),
        };
        self.moving = !g.close_enough(cx);
        let mut node = Objective::new(0, "goto", Kind::Taken);
        node.is_order = true;
        g.gear = super::goto::GearRule::Skip;
        g.act(&mut node, cx);
        if !cx.body.in_water && self.close_to(cx, CLOSE) {
            self.watch(cx, target);
            if !g.run(cx) {
                o.force_walk = true;
            }
        }
        self.order = Some(g);
    }

    /// Too close for a good gun the bot uses or would rather use (§10.10).
    fn should_back_off(&self, cx: &Cx<'_>) -> bool {
        let Some(gun) = &self.good_ranged else {
            return false;
        };
        if !self.close_to(cx, CLOSE) {
            return false;
        }
        let s = Situation {
            prefer_melee: false,
            ..self.situation(cx, false)
        };
        !self.weapon.as_ref().is_some_and(|w| {
            w.def.kind == ArmKind::Melee
                && arms::priority(cx.world, &s, w) >= arms::priority(cx.world, &s, gun)
        })
    }

    /// The way back from the enemies in the room; `None` between two of
    /// them or at the wall.
    fn back_off(&self, cx: &mut Cx<'_>) -> Option<Vec2> {
        let hull = cx.body.hull?;
        let hs = cx.world.get::<HullState>(hull)?.clone();
        let me = cx.me();
        let mut rooms = vec![hull];
        rooms.extend(hs.linked.iter().copied());
        let enemies: Vec<[f32; 2]> = rooms
            .iter()
            .flat_map(|&h| crate::sim::ai::hulls::threats_in(cx.world, me, h))
            .filter_map(|e| items::world_pos(cx.world, e))
            .collect();
        let mut v = Vec2::ZERO;
        let mut side = 0.0f32;
        for p in enemies {
            let d = [cx.body.world[0] - p[0], cx.body.world[1] - p[1]];
            let mut dir = if d[0] == 0.0 { 0.0 } else { d[0].signum() };
            if dir == 0.0 {
                if side != 0.0 {
                    continue;
                }
                dir = if cx.rand(0.0, 1.0) > 0.5 { 1.0 } else { -1.0 };
            }
            if side != 0.0 && dir != side {
                return None;
            }
            side = dir;
            let k = (MELEE_DISTANCE / d[0].hypot(d[1])).clamp(0.1, 10.0);
            v.x += dir * k;
            if cx.body.climbing && d[1] != 0.0 {
                v.y += d[1].signum() * k;
            }
        }
        let left = hs.rect.x as f32 + EDGE;
        let right = (hs.rect.x + hs.rect.w) as f32 - EDGE;
        let room = v.x < 0.0 && cx.body.pos[0] > left || v.x > 0.0 && cx.body.pos[0] < right;
        room.then_some(v)
    }

    /// Runs to a safe room (§10.10 retreat).
    fn flee(&mut self, o: &mut Objective, cx: &mut Cx<'_>, target: [f32; 2]) {
        self.moving = true;
        let me = cx.me();
        let team = crate::sim::info::team_of(cx.world, me);
        let human = cx
            .world
            .get::<Character>(self.enemy)
            .is_some_and(|c| c.species.eq_ignore_ascii_case("human"));
        let home = cx
            .body
            .sub
            .is_some_and(|s| conduct::sub_team(cx.world, s) == team);
        if !human && !home && crate::sim::pvp::plays(cx.world, team) {
            let delay = cx.rand(0.0, 1.0);
            cx.say("dialogcombatretreating", &[], delay, 20.0);
        }
        for uid in [&mut self.follow, &mut self.seek_ammo] {
            o.remove_sub(uid.take());
        }
        if self.shelter.is_some() && self.shelter == cx.body.hull && self.enemy_in_sight(cx) {
            self.shelter = None;
        }
        if cx.body.sub.is_none() {
            // Swim away.
            let d = [cx.body.world[0] - target[0], cx.body.world[1] - target[1]];
            let l = d[0].hypot(d[1]);
            if l > 0.0 && l < MAX_DISTANCE {
                cx.brain.steering.reset();
                super::swim::release_secondary(cx.world, me);
                cx.brain.steering.manual(Vec2::new(d[0] / l, d[1] / l));
                cx.avoid(LOOK_AHEAD, 2.0);
                return;
            }
        }
        if self.shelter.is_none() {
            o.remove_sub(self.retreat.take());
            if self.shelter_timer > 0.0 {
                self.shelter_timer -= cx.dt;
            } else {
                let choice = Choice {
                    other_subs: team != Team::FriendlyNpc,
                    visible: false,
                };
                let Some(found) = self.search.best_hull(cx, choice) else {
                    self.search.escape(cx);
                    return;
                };
                self.shelter = found;
                self.shelter_timer = cx.rand(0.9, 1.1);
            }
        }
        match self.shelter.filter(|&h| Some(h) != cx.body.hull) {
            Some(h) if self.retreat.is_none() => {
                let mut g = GoTo::new(GoToTarget::Entity(h), 50.0);
                g.path_outside = false;
                g.speak = false;
                g.priority = Some(0.0);
                let uid = cx.uid();
                self.retreat =
                    Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
            }
            Some(_) => {}
            // Nowhere to go: at least away from the enemy in the room.
            None if self.enemy_in_sight(cx) => self.search.escape(cx),
            None => {}
        }
    }

    /// Goes for the enemy (§10.10 engage).
    fn engage(&mut self, o: &mut Objective, cx: &mut Cx<'_>, target: [f32; 2]) {
        if cx.body.hands_disabled {
            self.mode = Mode::Retreat;
            cx.brain.steering.reset();
            return;
        }
        let me = cx.me();
        let Some(arm) = self.weapon.clone() else {
            o.remove_sub(self.follow.take());
            cx.brain.steering.reset();
            return;
        };
        self.shelter = None;
        for uid in [
            &mut self.retreat,
            &mut self.seek_ammo,
            &mut self.seek_weapon,
        ] {
            o.remove_sub(uid.take());
        }
        if cx.body.sub.is_none() && arm.def.kind == ArmKind::Melee {
            let d = (target[0] - cx.body.world[0]).hypot(target[1] - cx.body.world[1]);
            cx.brain.steering.reset();
            if d > arm.def.range {
                self.moving = true;
                super::swim::release_secondary(cx.world, me);
                let t = super::to_host_m(cx.world, target, None);
                let host = cx.nav().host();
                cx.brain.steering.seek_simple(host, t, 10.0);
                cx.avoid(LOOK_AHEAD, 15.0);
            }
            return;
        }
        let team = crate::sim::info::team_of(cx.world, me);
        let foreign = cx
            .body
            .sub
            .is_some_and(|s| conduct::sub_team(cx.world, s) != team);
        // A guard does not chase anybody through a foreign submarine.
        if team == Team::FriendlyNpc
            && foreign
            && !cx.body.climbing
            && !conduct::sees(cx.world, me, self.enemy)
        {
            cx.brain.steering.reset();
            o.remove_sub(self.follow.take());
            return;
        }
        if self.blocked && self.blocked_distance <= 0.0 {
            self.blocked_distance = CLOSE * cx.rand(1.0, 1.3);
        }
        let distance = match arm.def.kind {
            ArmKind::Ranged if self.blocked => self.blocked_distance,
            ArmKind::Ranged => RANGED_DISTANCE,
            ArmKind::Melee | ArmKind::Tool => arm.def.range,
            ArmKind::Other => 50.0,
        };
        self.approach(o, cx, distance);
        if self.blocked {
            o.force_walk = true;
        }
    }

    /// The follow go-to toward the enemy, with this close-enough distance.
    fn approach(&mut self, o: &mut Objective, cx: &mut Cx<'_>, distance: f32) {
        let enemy = self.enemy;
        let uid = cx.uid();
        o.try_add(&mut self.follow, || {
            let mut g = GoTo::new(GoToTarget::Entity(enemy), distance);
            g.repeat = true;
            g.path_outside = false;
            g.ignore_if_dead = true;
            g.euclidean = false;
            g.speak = false;
            g.priority = Some(0.0);
            Some(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))))
        });
        let follow = self.follow;
        if let Some(Kind::GoTo(g)) = o
            .subs
            .iter_mut()
            .find(|s| Some(s.uid) == follow)
            .map(|s| &mut s.kind)
        {
            g.close_enough = distance.max(50.0);
            self.moving = !g.close_enough(cx);
        }
    }

    /// The enemy lies: walks up and handcuffs it (§10.9, §10.10).
    fn arrest(&mut self, o: &mut Objective, cx: &mut Cx<'_>, d: f32) {
        let me = cx.me();
        for uid in [
            &mut self.retreat,
            &mut self.seek_ammo,
            &mut self.seek_weapon,
        ] {
            o.remove_sub(uid.take());
        }
        if !arms::has_both_hands(cx.world, me) {
            o.remove_sub(self.follow.take());
            o.abandon = true;
            return;
        }
        if d <= ARREST_DISTANCE {
            if arrest_step(cx, self.enemy) {
                o.completed = true;
            }
            return;
        }
        // Outpost guards always have a pair.
        if crate::sim::info::team_of(cx.world, me) == Team::FriendlyNpc
            && items::find_in_inventory(cx.world, me, &["handlocker"]).is_none()
        {
            super::get_item::spawn_in_inventory(cx, "handcuffs");
        }
        self.approach(o, cx, ARREST_DISTANCE * 0.5);
    }

    /// Child callbacks.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let is = |uid: Option<u64>| uid == Some(child.uid);
        if is(self.follow) || is(self.retreat) {
            if is(self.follow) {
                self.follow = None;
            } else {
                self.retreat = None;
                self.shelter = None;
            }
            if !done {
                if self.enemy_in_sight(cx) {
                    // In one room with the enemy: stay and fight.
                    cx.brain.steering.reset();
                } else {
                    o.abandon = true;
                }
            }
        } else if is(self.seek_ammo) {
            self.seek_ammo = None;
            if !done {
                cx.brain.steering.reset();
                if let Some(w) = self.weapon.take() {
                    self.ignored.push((w.item, w.def.component));
                    self.ignore_timer = FORGET_IGNORED;
                }
            }
        } else if is(self.seek_weapon) {
            self.seek_weapon = None;
            if !done {
                if self.weapon.is_none() {
                    self.no_weapons(cx);
                } else if cx.orders.current_identifier != "fightintruders"
                    && !cx.orders.has("fightintruders")
                {
                    self.mode = Mode::Defensive;
                }
            }
        }
        true
    }
}

/// The bot gets these rounds without end (outpost NPCs, bandits).
fn spawns(world: &World, me: Entity, wanted: &[String]) -> bool {
    let team = crate::sim::info::team_of(world, me);
    if matches!(team, Team::Team1 | Team::Team2) {
        return false;
    }
    world
        .get::<crate::sim::npcs::OutpostNpc>(me)
        .is_some_and(|n| {
            n.endless.iter().any(|id| {
                let tags = items::prefab_tags(world, id);
                wanted.iter().any(|w| {
                    w.eq_ignore_ascii_case(id) || tags.iter().any(|t| t.eq_ignore_ascii_case(w))
                })
            })
        })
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
