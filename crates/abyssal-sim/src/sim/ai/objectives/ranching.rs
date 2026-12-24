// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Looking after the animals of a pen: playing with unhappy pets, putting
//! food into the trough.
//!
//! Rules: `docs/specs/home-harbor/09-animals.md` §5.

use bevy_ecs::prelude::Entity;

use super::get_item::GetItem;
use super::goto::{GoTo, GoToTarget};
use crate::sim::ai::objective::{Cx, Kind, Objective, default_priority};
use crate::sim::ai::{conduct, items};
use crate::sim::makers::animals;

/// Seconds between two looks at the pen.
const INTERVAL: f32 = 5.0;
/// Pens this much farther away than the nearest one (the difference of the
/// squares, px) are as good as it.
const AS_NEAR: f32 = 10_000.0;
/// Seconds before the same is said again.
const SAY_AGAIN: f32 = 60.0;
/// What goes into the trough.
const FOOD: &str = "ranchingfood";
/// How near a pet must be to play with it (px): as for anybody a bot walks
/// to without a distance of its own; pets are on the floor.
const NEAR: f32 = 100.0;

/// Looks after one pen.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranch {
    /// The trough of the pen.
    pub pen: Entity,
    delay: f32,
    /// The way to an unhappy pet.
    way: Option<(u64, Entity)>,
    /// Food on its way.
    food: Option<u64>,
    done: bool,
}

impl Ranch {
    /// Work at one of the nearest pens that need somebody; `None`: none
    /// does.
    pub fn kind(cx: &mut Cx<'_>) -> Option<Kind> {
        let me = cx.body.world;
        let here = cx.body.sub;
        let pens = animals::pens_to_tend(cx.world);
        let mut pens: Vec<(f32, Entity)> = { pens.into_iter() }
            .filter(|&p| conduct::subs_connected(cx.world, here, conduct::sub_of(cx.world, p)))
            .filter_map(|p| {
                let at = items::world_pos(cx.world, p)?;
                Some(((at[0] - me[0]).powi(2) + (at[1] - me[1]).powi(2), p))
            })
            .collect();
        let nearest = pens.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        pens.retain(|p| p.0 <= nearest + AS_NEAR);
        if pens.is_empty() {
            return None;
        }
        let k = (cx.rand(0.0, 1.0) * pens.len() as f32) as usize;
        let (_, pen) = pens[k.min(pens.len() - 1)];
        Some(Kind::Ranch(Box::new(Self {
            pen,
            delay: INTERVAL,
            way: None,
            food: None,
            done: false,
        })))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.way = None;
        self.food = None;
        self.done = false;
    }

    /// Nothing is left to do.
    pub fn completed(&self) -> bool {
        self.done
    }

    /// Priority.
    pub fn priority(&self, o: &mut Objective) -> f32 {
        o.force_walk = true;
        default_priority(o)
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        self.delay -= cx.dt;
        if self.delay > 0.0 {
            cx.brain.steering.reset();
            return;
        }
        self.delay = INTERVAL;
        if animals::herds_outgrow(cx.world) {
            cx.say("dialogranching.overcapacity", &[], 0.0, SAY_AGAIN);
        }
        let beasts = animals::in_pen(cx.world, self.pen);
        let sad = animals::unhappy(cx.world, &beasts);
        if !sad.is_empty() {
            cx.say("dialogranching.unhappy", &[], 0.0, SAY_AGAIN);
            let k = (cx.rand(0.0, 1.0) * sad.len() as f32) as usize;
            let pet = sad[k.min(sad.len() - 1)];
            let uid = cx.uid();
            let mut g = GoTo::new(GoToTarget::Entity(pet), NEAR);
            g.force_walk = true;
            self.way = Some((uid, pet));
            o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false);
        } else if !beasts.is_empty() && items::contained(cx.world, self.pen).is_empty() {
            let uid = cx.uid();
            let mut g = GetItem::tags(&[FOOD], false);
            g.contain_into = Some(self.pen);
            g.ignored_containers = vec!["donttakeitems".to_owned()];
            self.food = Some(uid);
            let get = Objective::new(uid, "getitem", Kind::GetItem(Box::new(g)));
            o.add_sub(get, false);
        } else {
            self.done = true;
        }
    }

    /// A child is over.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = child.uid;
        if let Some((_, pet)) = self.way.take_if(|w| w.0 == uid) {
            if done {
                crate::sim::pets::play(cx.world, pet, cx.me());
            }
            return true;
        }
        if self.food.take_if(|f| *f == uid).is_none() {
            return false;
        }
        if done {
            cx.say("dialogranching.food", &[], 0.0, SAY_AGAIN);
        } else {
            cx.say("dialogranching.failfindfood", &[], 0.0, SAY_AGAIN);
            o.abandon = true;
        }
        true
    }
}
