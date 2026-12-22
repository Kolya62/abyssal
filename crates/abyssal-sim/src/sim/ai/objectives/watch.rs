// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Watchfulness: going where an enemy was heard, and searching the pockets
//! of visitors.
//!
//! Rules: docs/specs/ai-objectives.md §15 (inspect noises), §17.6 (find
//! thieves; the loop is in [`super::loops`]).
//!
//! Not modelled: "in a conversation" is known for the player's talks with
//! outpost people only, not for every open event conversation.

use abyssal_core::collections::HashMap;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::combat::{Abort, Combat, Mode};
use super::get_item::GetItem;
use super::goto::{GoTo, GoToTarget};
use super::loops::{LoopKind, valid_target};
use crate::sim::EntityOrder;
use crate::sim::ai::manager::AUTONOMOUS_CEILING;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::targets::AiTarget;
use crate::sim::ai::{conduct, hulls, items, theft};
use crate::sim::characters::{Character, drag};

// Matches original behaviour: `ai-objectives.md` §15.
const NOISE_PRIORITY: f32 = 10.0;
const NOISE_INTERVAL: f32 = 1.0;
const NOISE_EXPIRES: f32 = 60.0;
// Matches original behaviour: `ai-objectives.md` §17.6.
const ROUND_START: f64 = 30.0;
const SEARCH_RANGE: f32 = 200.0;
const CRIMINAL_RANGE: f32 = 500.0;
const SEARCH_AGAIN: [f64; 2] = [120.0, 30.0];
const SEARCH_TIME: f32 = 5.0;
const WARN_TIME: [f32; 2] = [5.0, 3.0];
const DEFAULT_PROBABILITY: f32 = 0.2;
const LOOK_INTERVAL: f32 = 5.0;

/// When each character was last searched (s).
#[derive(Resource, Debug, Default)]
pub struct Searched(pub HashMap<Entity, f64>);

fn now(world: &World) -> f64 {
    world.resource::<crate::sim::TickCount>().0 as f64 * crate::sim::STEP
}

/// Inspect noises (§15).
#[derive(Debug, Clone, PartialEq)]
pub struct InspectNoises {
    timer: f32,
    expiry: f32,
    goto: Option<u64>,
    hull: Option<Entity>,
    urgency: f32,
}

impl InspectNoises {
    /// New; `delay` = the first check's.
    pub fn new(delay: f32) -> Self {
        Self {
            timer: delay,
            expiry: 0.0,
            goto: None,
            hull: None,
            urgency: 0.0,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.forget();
    }

    fn forget(&mut self) {
        self.goto = None;
        self.hull = None;
        self.urgency = 0.0;
        self.expiry = 0.0;
    }

    /// Priority: that of the walk to the noise.
    pub fn priority(&self, o: &Objective) -> f32 {
        if self.goto.is_some_and(|g| o.has_sub(g)) {
            self.urgency
        } else {
            0.0
        }
    }

    /// Listens once a second.
    pub fn update(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        self.timer -= cx.dt;
        if self.timer <= 0.0 {
            self.timer = NOISE_INTERVAL;
            self.listen(o, cx);
        }
        let walking = cx.orders.current_identifier == o.identifier;
        if self.goto.is_some() && !walking {
            self.expiry += cx.dt;
            if self.expiry > NOISE_EXPIRES {
                o.remove_sub(self.goto);
                self.forget();
            }
        }
    }

    fn listen(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let Some(hull) = cx.body.hull else {
            return;
        };
        let me = cx.me();
        let sources = cx.world.resource::<EntityOrder>().items.clone();
        for i in sources {
            if !items::has_tag(cx.world, i, "provocativetohumanai") {
                continue;
            }
            let Some(sound) = cx
                .world
                .get::<AiTarget>(i)
                .filter(|t| !t.is_indetectable())
                .map(|t| t.sound)
            else {
                continue;
            };
            let who = items::root_of(cx.world, i);
            if !valid_target(
                cx.world,
                me,
                cx.body.sub,
                &LoopKind::FightIntruders { anywhere: false },
                who,
                &[],
            ) {
                continue;
            }
            let (Some(there), Some(p)) = (
                cx.world.get::<Character>(who).and_then(|c| c.hull),
                items::world_pos(cx.world, who),
            ) else {
                continue;
            };
            let far = hulls::distance_through(cx.world, (hull, cx.body.world), (there, p), 2.0);
            if far.is_none_or(|d| d > sound) {
                continue;
            }
            cx.say("dialogheardenemy", &[], 0.0, 30.0);
            if self.goto.is_some() {
                self.urgency = (self.urgency + NOISE_PRIORITY).min(AUTONOMOUS_CEILING);
                let walking = cx.orders.current_identifier == o.identifier;
                if walking || self.hull == Some(there) {
                    continue;
                }
                o.remove_sub(self.goto);
            } else {
                self.urgency = NOISE_PRIORITY;
            }
            let uid = cx.uid();
            let mut g = GoTo::new(GoToTarget::Entity(there), 0.0);
            g.speak = false;
            self.hull = Some(there);
            self.expiry = 0.0;
            self.goto =
                Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
        }
    }

    /// The walk ended.
    pub fn on_child_done(&mut self, child: &Objective) -> bool {
        if Some(child.uid) == self.goto {
            self.forget();
        }
        true
    }
}

/// Somebody a guard may search (§17.6), distance and time aside.
fn suspect(cx: &Cx<'_>, t: Entity) -> bool {
    let (w, me) = (&*cx.world, cx.me());
    let Some(c) = w.get::<Character>(t) else {
        return false;
    };
    let team = crate::sim::info::team_of(w, t);
    let climbing = w
        .get::<crate::sim::characters::Ragdoll>(t)
        .is_some_and(|r| r.anim.state.climbing());
    t != me
        && c.alive
        && !c.removed
        && !c.incapacitated
        && c.hull.is_some()
        && cx.body.sub.is_some()
        && conduct::sub_of(w, t) == cx.body.sub
        && matches!(team, Team::Team1 | Team::Team2)
        && team != crate::sim::info::team_of(w, me)
        && !super::combat::handcuffed(w, t)
        && !climbing
        && !crate::sim::npcs::in_conversation(w, t)
        && !cx
            .others
            .iter()
            .any(|s| s.e != me && !s.controlled && s.after == Some(t))
}

/// A target of the find-thieves loop now.
pub fn valid(cx: &Cx<'_>, t: Entity) -> bool {
    let w = &*cx.world;
    let criminal = conduct::is_criminal(w, t);
    let range = if criminal {
        CRIMINAL_RANGE
    } else {
        SEARCH_RANGE
    };
    let last = w
        .get_resource::<Searched>()
        .and_then(|s| s.0.get(&t).copied());
    now(w) > ROUND_START
        && suspect(cx, t)
        && conduct::distance(w, cx.me(), t) <= range
        && last.is_none_or(|l| now(w) >= l + SEARCH_AGAIN[usize::from(criminal)])
}

fn searched(world: &mut World, t: Entity) {
    let at = now(world);
    if let Some(mut s) = world.get_resource_mut::<Searched>() {
        s.0.insert(t, at);
    }
}

/// Whether the guard searches this one: always criminals, others by the
/// campaign's setting and the location's opinion of the crew.
fn picks(cx: &mut Cx<'_>, t: Entity) -> bool {
    if conduct::is_criminal(cx.world, t) {
        return true;
    }
    let [low, high] = crate::sim::difficulty::rules(cx.world)
        .pat_down
        .unwrap_or([DEFAULT_PROBABILITY; 2]);
    let p = high + (low - high) * crate::sim::npcs::outpost_opinion(cx.world).unwrap_or(0.5);
    cx.rand(0.0, 1.0) < p
}

/// The child for a new target of the loop; `None` when it is let pass.
pub fn search_or_pass(cx: &mut Cx<'_>, t: Entity, uid: u64) -> Option<Objective> {
    if picks(cx, t) {
        return Some(Search::objective(uid, t));
    }
    searched(cx.world, t);
    None
}

/// Every few seconds: somebody openly wears or holds what was stolen.
pub fn look_around(cx: &mut Cx<'_>, timer: &mut f32) {
    if *timer > 0.0 || cx.body.climbing {
        *timer -= cx.dt;
        return;
    }
    *timer = LOOK_INTERVAL;
    if cx.brain.current_safety < hulls::SAFE {
        return;
    }
    let me = cx.me();
    for t in cx.world.resource::<EntityOrder>().characters.clone() {
        let shows = suspect(cx, t)
            && items::worn(cx.world, t)
                .into_iter()
                .chain(items::held(cx.world, t))
                .any(|i| theft::illegitimate_for(cx.world, t, i))
            && conduct::sees(cx.world, me, t);
        let last = cx
            .world
            .get_resource::<Searched>()
            .and_then(|s| s.0.get(&t).copied());
        let already = last.is_some_and(|l| now(cx.world) < l + f64::from(2.0 * LOOK_INTERVAL));
        if shows && !already {
            let uid = cx.uid();
            cx.brain.follow_ups.push(Search::objective(uid, t));
            searched(cx.world, t);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Approach,
    Inspect,
    Warn,
}

/// Check stolen items (§17.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Search {
    /// Who.
    pub target: Entity,
    step: Step,
    timer: f32,
    found: Vec<Entity>,
    goto: Option<u64>,
    /// Over.
    pub done: bool,
}

impl Search {
    /// An objective node.
    pub fn objective(uid: u64, target: Entity) -> Objective {
        let s = Self {
            target,
            step: Step::Approach,
            timer: SEARCH_TIME,
            found: Vec::new(),
            goto: None,
            done: false,
        };
        Objective::new(uid, "check stolen items", Kind::Search(Box::new(s)))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.step = Step::Approach;
        self.timer = SEARCH_TIME;
        self.goto = None;
    }

    /// Both stand in safe rooms.
    fn safe(&self, cx: &Cx<'_>) -> bool {
        let there = cx.world.get::<Character>(self.target).and_then(|c| c.hull);
        cx.brain.current_safety >= hulls::SAFE && !cx.brain.is_unsafe(there)
    }

    /// Priority.
    pub fn priority(&self, _o: &Objective, cx: &Cx<'_>) -> f32 {
        if self.safe(cx) {
            AUTONOMOUS_CEILING
        } else {
            0.0
        }
    }

    fn criminal(&self, cx: &Cx<'_>) -> bool {
        conduct::is_criminal(cx.world, self.target)
    }

    fn line(&self, cx: &mut Cx<'_>, plain: &str, criminal: &str) {
        let line = if self.criminal(cx) { criminal } else { plain };
        cx.say(line, &[], 0.0, 0.0);
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.step != Step::Warn && crate::sim::npcs::in_conversation(cx.world, self.target) {
            o.abandon = true;
            return;
        }
        match self.step {
            Step::Approach => {
                if self.goto.is_some_and(|g| o.has_sub(g)) {
                    return;
                }
                let uid = cx.uid();
                let mut g = GoTo::new(GoToTarget::Entity(self.target), 0.0);
                g.speak = false;
                self.goto =
                    Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
            }
            Step::Inspect => self.inspect(o, cx),
            Step::Warn => self.warn(o, cx),
        }
    }

    fn inspect(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let (me, t) = (cx.me(), self.target);
        if self.timer > 0.0 {
            let Some(p) = items::world_pos(cx.world, t) else {
                o.abandon = true;
                return;
            };
            let d = [p[0] - cx.body.world[0], p[1] - cx.body.world[1]];
            let far = d[0].hypot(d[1]);
            let reach = drag::BREAK_FREE_DISTANCE * 100.0;
            if far > reach {
                if far > 2.0 * reach || !conduct::sees(cx.world, me, t) {
                    self.step = Step::Approach;
                } else if d[0].abs() > 2.0 * d[1].abs() {
                    cx.brain
                        .steering
                        .manual(abyssal_physics::Vec2::new(d[0].signum(), 0.0));
                } else {
                    cx.brain.steering.reset();
                }
                return;
            }
            if far < reach / 2.0 {
                cx.brain.steering.reset();
            }
            drag::select(cx.world, me, t);
            self.timer -= cx.dt;
            let moves = cx
                .world
                .get::<crate::sim::characters::Ragdoll>(t)
                .is_some_and(|r| r.target_movement.x.abs() > 1.0);
            if self.timer < SEARCH_TIME - 1.0 && moves {
                cx.say("dialogcheckstolenitems.holdstill", &[], 0.0, 3.0);
            }
            return;
        }
        if drag::selected(cx.world, me) != Some(t) {
            o.abandon = true;
            return;
        }
        if self.found.is_empty() {
            self.line(
                cx,
                "dialogcheckstolenitems.nostolenitems",
                "dialogcheckstolenitems.nostolenitems.criminal",
            );
            self.finish(o, cx);
        } else {
            cx.say("dialogcheckstolenitems.warn", &[], 0.0, 0.0);
            self.step = Step::Warn;
            self.timer = WARN_TIME[usize::from(self.criminal(cx))];
        }
        drag::release(cx.world, me);
    }

    fn warn(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if self.timer > 0.0 {
            self.timer -= cx.dt;
            return;
        }
        let t = self.target;
        let kept: Vec<Entity> = self
            .found
            .iter()
            .copied()
            .filter(|&i| items::owns(cx.world, t, i))
            .collect();
        let player = crate::sim::ai::reactions::is_player(cx.world, t);
        if !kept.is_empty() && player {
            self.line(
                cx,
                "dialogcheckstolenitems.arrest",
                "dialogcheckstolenitems.arrest.criminal",
            );
            let criminal = self.criminal(cx);
            let mut c = Combat::new(t, Mode::Arrest);
            c.allow_hold_fire = !criminal;
            c.speak_warnings = !criminal;
            c.abort = Abort::EmptyPockets { criminal };
            let uid = cx.uid();
            cx.brain
                .follow_ups
                .push(Objective::new(uid, "combat", Kind::Combat(Box::new(c))));
            for i in kept {
                theft::found_on(cx.world, i, t);
            }
        } else {
            for i in kept {
                items::drop_item(cx.world, t, i);
            }
            cx.say("dialogcheckstolenitems.comply", &[], 0.0, 0.0);
        }
        for &i in &self.found {
            let uid = cx.uid();
            let g = GetItem::specific(i, false);
            let mut back = Objective::new(uid, "getitem", Kind::GetItem(Box::new(g)));
            back.base_priority = 10.0;
            cx.brain.follow_ups.push(back);
        }
        self.finish(o, cx);
    }

    fn finish(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        searched(cx.world, self.target);
        self.done = true;
        o.completed = true;
    }

    /// The guard has reached the target, or not.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) != self.goto {
            return false;
        }
        self.goto = None;
        if !done || cx.body.climbing || !self.safe(cx) {
            o.abandon = true;
            return true;
        }
        self.step = Step::Inspect;
        let t = self.target;
        self.found = items::inventory_items(cx.world, t)
            .into_iter()
            .filter(|&i| theft::illegitimate_for(cx.world, t, i))
            .collect();
        self.line(
            cx,
            "dialogcheckstolenitems",
            "dialogcheckstolenitems.criminal",
        );
        true
    }
}
