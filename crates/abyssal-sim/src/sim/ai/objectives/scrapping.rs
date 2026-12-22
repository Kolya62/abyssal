// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Taking marked items apart: carry one to a deconstructor and switch it
//! on.
//!
//! Rules: docs/specs/ai-objectives.md §17.5 (the loop is in
//! [`super::loops`]).

use bevy_ecs::prelude::{Entity, World};

use super::carry::{MoveItem, Room};
use super::distance_factor;
use super::goto::{EndFilter, GoTo, GoToTarget};
use crate::sim::ai::nav::can_reach;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{conduct, hulls, items};
use crate::sim::fabricators::DeconstructorState;
use crate::sim::inventory::{EcsFacts, Inventories};
use crate::sim::items::RuntimePrefabs;
use crate::sim::{EntityOrder, ItemRef};

/// The least worth of a deconstructor far away.
const FAR: f32 = 0.2;

fn recipe(world: &World, item: Entity) -> Option<&abyssal_content::prefabs::recipes::Deconstruct> {
    let r = world.get::<ItemRef>(item)?;
    let p = world.get_resource::<RuntimePrefabs>()?.0.get(r.prefab)?;
    p.deconstruct.as_ref()
}

/// Every product needs a second item, so nobody can take it apart alone.
pub fn needs_company(world: &World, item: Entity) -> bool {
    recipe(world, item).is_some_and(|d| {
        !d.outputs.is_empty() && d.outputs.iter().all(|o| !o.required_other_item.is_empty())
    })
}

/// A deconstructor the bot may use at all.
fn usable(cx: &Cx<'_>, d: Entity) -> bool {
    let w = &*cx.world;
    let team = crate::sim::info::team_of(w, cx.me());
    w.get::<DeconstructorState>(d).is_some()
        && conduct::sub_of(w, d).is_some_and(|s| {
            hulls::teams_friendly(team, conduct::sub_team(w, s))
                && conduct::subs_connected(w, cx.body.sub, Some(s))
        })
        && items::accessible(w, cx.me(), d)
}

/// There is a deconstructor aboard.
pub fn any_deconstructor(cx: &Cx<'_>) -> bool {
    let all = &cx.world.resource::<EntityOrder>().items;
    all.iter().any(|&d| usable(cx, d))
}

/// Deconstruct item (§17.5).
#[derive(Debug, Clone, PartialEq)]
pub struct ScrapItem {
    /// The item.
    pub item: Entity,
    machine: Option<Entity>,
    carry: Option<u64>,
    goto: Option<u64>,
    done: bool,
}

impl ScrapItem {
    /// An objective node.
    pub fn objective(uid: u64, item: Entity) -> Objective {
        let s = Self {
            item,
            machine: None,
            carry: None,
            goto: None,
            done: false,
        };
        Objective::new(uid, "deconstruct item", Kind::Scrap(Box::new(s)))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.carry = None;
        self.goto = None;
    }

    /// The closest machine that takes the item (§17.5).
    fn find_machine(&self, cx: &Cx<'_>) -> Option<Entity> {
        let w = &*cx.world;
        let at = items::world_pos(w, self.item)?;
        let store = w.get_resource::<Inventories>()?;
        let f = EcsFacts::new(w)?;
        let id = items::id_of(w, self.item)?;
        let products = recipe(w, self.item).map(|r| &r.outputs);
        let mut best = (0.0, None);
        for &d in &w.resource::<EntityOrder>().items {
            if !usable(cx, d) {
                continue;
            }
            let takes = items::id_of(w, d)
                .and_then(|i| store.owned_by(i).first().copied())
                .is_some_and(|inv| {
                    store.get(inv).is_some_and(|x| {
                        (0..x.slots.len())
                            .any(|k| store.can_put_in_slot(&f, id, inv, k, false, false))
                    })
                });
            let able = products.is_none_or(|p| {
                p.is_empty()
                    || p.iter().any(|o| {
                        o.required_deconstructor.is_empty()
                            || o.required_deconstructor
                                .iter()
                                .any(|t| items::matches(w, d, t))
                    })
            });
            let Some(p) = items::world_pos(w, d).filter(|_| takes && able) else {
                continue;
            };
            let v = distance_factor(at, p, FAR, 3.0, 10_000.0, 1.0);
            if v > best.0 {
                best = (v, Some(d));
            }
        }
        best.1
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if !o.subs.is_empty() {
            return;
        }
        if self.machine.is_none() {
            self.machine = self.find_machine(cx);
        }
        let Some(machine) = self.machine else {
            o.abandon = true;
            return;
        };
        let uid = cx.uid();
        let mut m = MoveItem::fetching(self.item, machine, true);
        m.room = Some(Room::default());
        self.carry = Some(o.add_sub(m.objective(uid), false));
    }

    /// Completed, or given up when the item or the machine is not for bots.
    pub fn completed(&mut self, o: &mut Objective, cx: &Cx<'_>) -> bool {
        if self.done {
            return true;
        }
        let gone = cx.world.get::<crate::sim::GameId>(self.item).is_none();
        if gone
            || items::ignored_by_ai(cx.world, self.item)
            || self
                .machine
                .is_some_and(|m| items::ignored_by_ai(cx.world, m))
        {
            o.abandon = true;
        }
        false
    }

    fn start(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if let Some(m) = self.machine {
            crate::sim::fabricators::run::start_deconstructor(cx.world, m, cx.body.e);
            // The crew may leave before it is done.
            crate::sim::relocation::mark_output(cx.world, Some(cx.body.e), m, self.item);
        }
        self.done = true;
        o.completed = true;
    }

    /// The item is in the machine, or the bot has walked to it.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid != self.carry && uid != self.goto {
            return false;
        }
        let arrived = uid == self.goto;
        self.carry = None;
        self.goto = None;
        let Some(machine) = self.machine.filter(|_| done) else {
            o.abandon = true;
            return true;
        };
        if arrived || can_reach(cx.world, cx.me(), machine) {
            self.start(o, cx);
            return true;
        }
        let uid = cx.uid();
        let ce = GoTo::item_close_enough(cx.world, machine, 0.0);
        let mut g = GoTo::new(GoToTarget::Entity(machine), ce);
        g.end_filter = EndFilter::NearItem(machine);
        self.goto = Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
        true
    }

    /// Lets go of the item.
    pub fn drop_target(&self, cx: &mut Cx<'_>) {
        if items::owns(cx.world, cx.me(), self.item) {
            items::drop_item(cx.world, cx.me(), self.item);
        }
    }
}
