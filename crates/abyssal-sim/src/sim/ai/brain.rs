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
    /// Attack and heal memory (`ai-human.md` §6.4).
    pub attacks: super::reactions::AttackMemory,
    /// Intruders spotted by this tick's report (§5.1 step 1).
    pub spotted: Vec<Entity>,
    /// Objectives an objective's callback adds to the manager after the
    /// decision (`ai-human.md` §6.3 abort callbacks).
    pub follow_ups: Vec<super::objective::Objective>,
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
            attacks: super::reactions::AttackMemory::default(),
            spotted: Vec::new(),
            follow_ups: Vec::new(),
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
