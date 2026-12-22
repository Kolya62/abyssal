// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The human AI controller's state outside the objective manager.
//!
//! Rules: docs/specs/ai-human.md §2 (controller state), §4.3 (the bot's
//! view of hull safety and its cache), §4.4 (unsafe and dirty hulls).

use abyssal_content::jobs::IdleBehavior;
use bevy_ecs::prelude::{Entity, World};

use super::hulls::{self, SafetyFlags};
use super::steering::Steering;

// Matches original behaviour: the safety cache staleness (§4.3).
const CACHE_TIME: f32 = 0.5;

/// Controller state (§2) without the objective manager.
#[derive(Debug, Clone)]
pub struct Brain {
    /// Steering managers.
    pub steering: Steering,
    /// Visible hulls (last computed).
    pub visible: Vec<Entity>,
    /// Visible-hull refresh counter (`ai-core.md` §3.3: −1 per decision).
    pub visible_counter: f32,
    /// Unsafe hulls (safety ≤ 40).
    pub unsafe_hulls: Vec<Entity>,
    /// Hulls a go-to could not reach.
    pub unreachable: Vec<Entity>,
    /// Ignored items.
    pub ignored_items: Vec<Entity>,
    /// Hulls to recompute in the next react cycle.
    pub dirty: Vec<Entity>,
    /// Cached safety per hull: (hull, value, staleness timer).
    pub known: Vec<(Entity, f32, f32)>,
    /// Safety of the current hull.
    pub current_safety: f32,
    /// The bot's own flags (§4.3).
    pub flags: SafetyFlags,
    /// Sort timer.
    pub sort_timer: f32,
    /// Report timer.
    pub report_timer: f32,
    /// React timer.
    pub react_timer: f32,
    /// Unreachable/ignored clear timer.
    pub clear_timer: f32,
    /// Flip timer (§8.3).
    pub flip_timer: f32,
    /// Idle behaviour (job).
    pub idle: IdleBehavior,
    /// Next objective uid.
    pub uids: u64,
    /// The bot's gear facts this decision (§4.2 step 1 pressure
    /// protection, §4.3 ignore oxygen, §7).
    pub gear: super::gear::Facts,
    /// Hull of the item the current order operates (§7.1 suit rule).
    pub order_item_hull: Option<Entity>,
    /// A suit search for the depth failed (`ai-objectives.md` §12).
    pub failed_suit_depth: bool,
    /// Items moved out of their slots to wear gear, re-equipped later
    /// (`ai-core.md` §3.9).
    pub unequipped: Vec<Entity>,
    /// The running stow move of unequipping (`ai-human.md` §7.4): uid.
    pub stow: Option<u64>,
    /// A combat objective with priority > 0 exists (find safety, §14.2).
    pub combat_active: bool,
    /// A return objective with priority > 0 exists (find safety, §14.2).
    pub returning: bool,
    /// It rescues somebody or is on a trip outside: a reason to be out
    /// there.
    pub out_on_duty: bool,
    /// It always attacks (somebody sent it to board an enemy).
    pub fearless: bool,
    /// It decides nothing for this long (s).
    pub pause: f32,
    /// Attack and heal memory (`ai-human.md` §6.4).
    pub attacks: super::reactions::AttackMemory,
    /// Whose small wounds the bot has already spoken about
    /// (`ai-objectives.md` §8.1).
    pub minor_wounds: Vec<Entity>,
    /// Intruders spotted by this tick's report (§5.1 step 1).
    pub spotted: Vec<Entity>,
    /// Somebody seen with the body of a fellow they killed (§5.1 step 5).
    pub body_dragger: Option<Entity>,
    /// Objectives an objective's callback adds to the manager after the
    /// decision (`ai-human.md` §6.3 abort callbacks).
    pub follow_ups: Vec<super::objective::Objective>,
    /// The facing stays as set in this decision, whatever the movement.
    pub keep_facing: bool,
    /// What the bot last went to that has an AI target (the selected AI
    /// target, `ai-core.md` §3.4).
    pub ai_target: Option<Entity>,
    /// State of the way outside (`ai-pathfinding.md` §8.2).
    pub outside: super::outside::Outside,
    /// The objective has nothing to do this tick: stroll as when idle.
    pub wander: bool,
    /// A bot this one treats: it holds still.
    pub hold_still: Option<Entity>,
    /// Somebody treats it: it stands still this tick.
    pub freeze: bool,
    /// How long a stranger has been dragging it, and how much longer it
    /// refuses quickly.
    pub dragged: [f32; 2],
    /// It treats somebody right now.
    pub treating: bool,
    /// Too long outside: no fight is started any more
    /// (`ai-objectives.md` §17.7).
    pub peaceful_outside: bool,
    /// Some autonomous objective failed since they were made.
    pub objectives_failed: bool,
    /// The autonomous objectives are to be made anew (§13.2 step 2).
    pub recreate: bool,
    /// Time to the next look at the ceiling (§8.1), and what it found.
    pub ceiling: (f32, bool),
    /// The objective crouches this tick.
    pub crouch: bool,
    /// Time to the next look for enemies (§6.2).
    pub enemy_check: f32,
    /// The death of the character was handled (§6.8 hostile marking).
    pub death_handled: bool,
}

impl Brain {
    /// A new controller state with the construction draws done by the
    /// caller (`ai-core.md` §2.2, `ai-human.md` §2).
    pub fn new(steering: Steering, sort: f32, report: f32, react: f32, idle: IdleBehavior) -> Self {
        Self {
            steering,
            visible: Vec::new(),
            visible_counter: 0.0,
            unsafe_hulls: Vec::new(),
            unreachable: Vec::new(),
            ignored_items: Vec::new(),
            dirty: Vec::new(),
            known: Vec::new(),
            current_safety: 100.0,
            flags: SafetyFlags::default(),
            sort_timer: sort,
            report_timer: report,
            react_timer: react,
            clear_timer: 0.0,
            flip_timer: 0.0,
            idle,
            uids: 0,
            gear: super::gear::Facts::default(),
            order_item_hull: None,
            failed_suit_depth: false,
            unequipped: Vec::new(),
            stow: None,
            combat_active: false,
            returning: false,
            out_on_duty: false,
            fearless: false,
            pause: 0.0,
            attacks: super::reactions::AttackMemory::default(),
            minor_wounds: Vec::new(),
            spotted: Vec::new(),
            body_dragger: None,
            follow_ups: Vec::new(),
            keep_facing: false,
            ai_target: None,
            outside: super::outside::Outside::default(),
            wander: false,
            hold_still: None,
            freeze: false,
            dragged: [0.0; 2],
            treating: false,
            peaceful_outside: false,
            objectives_failed: false,
            recreate: false,
            ceiling: (0.0, false),
            crouch: false,
            enemy_check: 0.0,
            death_handled: false,
        }
    }

    /// The bot's view of a hull's safety with the cache (§4.3): a cached
    /// value is returned while its timer is positive, whatever flags or
    /// list produced it.
    pub fn safety(
        &mut self,
        world: &World,
        me: Entity,
        hull: Option<Entity>,
        list: Option<&[Entity]>,
        pos: [f32; 2],
    ) -> f32 {
        let Some(h) = hull else {
            // Quirk: the bot view of "no hull" is inverted.
            return if self.gear.pressure_protected {
                0.0
            } else {
                100.0
            };
        };
        if let Some(k) = self.known.iter().find(|k| k.0 == h)
            && k.2 > 0.0
        {
            return k.1;
        }
        let v = hulls::safety(
            world,
            me,
            Some(h),
            list,
            pos,
            self.gear.pressure_protected,
            self.flags,
        );
        match self.known.iter_mut().find(|k| k.0 == h) {
            Some(k) => {
                k.1 = v;
                k.2 = CACHE_TIME;
            }
            None => self.known.push((h, v, CACHE_TIME)),
        }
        v
    }

    /// Refreshes a hull's membership in the unsafe set (§4.4).
    pub fn refresh(&mut self, world: &World, me: Entity, hull: Entity, pos: [f32; 2]) {
        let list = self
            .dirty
            .contains(&hull)
            .then(|| hulls::connected(world, hull, 1, false));
        let s = self.safety(world, me, Some(hull), list.as_deref(), pos);
        self.set_unsafe(hull, s <= hulls::SAFE);
    }

    /// Adds or removes a hull from the unsafe set.
    pub fn set_unsafe(&mut self, hull: Entity, is_unsafe: bool) {
        if is_unsafe {
            if !self.unsafe_hulls.contains(&hull) {
                self.unsafe_hulls.push(hull);
            }
        } else {
            self.unsafe_hulls.retain(|h| *h != hull);
        }
    }

    /// The hull is unsafe for this bot.
    pub fn is_unsafe(&self, hull: Option<Entity>) -> bool {
        hull.is_some_and(|h| self.unsafe_hulls.contains(&h))
    }

    /// Asks for a recomputation in the next react cycle.
    pub fn mark_dirty(&mut self, hull: Entity) {
        if !self.dirty.contains(&hull) {
            self.dirty.push(hull);
        }
    }
}
