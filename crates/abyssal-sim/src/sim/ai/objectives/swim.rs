// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Swimming parts of the go-to objective: entering through a hole, riding
//! an underwater scooter, refuelling a powered diving suit.
//!
//! Rules: docs/specs/ai-human.md §15.2 steps 2 and 11, §15.5;
//! docs/specs/ai-pathfinding.md §8.3.

use abyssal_content::prefabs::inventory::slot;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::get_item::{GetItem, put_any};
use super::goto::GoTo;
use super::{aim_at, gap_world, hull_world};
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{items, rays};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::inventory::{Facts, PutOptions, with_world_inventories};
use crate::sim::water::{GapState, HullState};

// Matches original behaviour: go-to constants (ai-human.md §15.2).
const GAP_DISTANCE: f32 = 500.0;
const GAP_INTERVAL: f32 = 1.0;
const SCOOTER_INTERVAL: f32 = 0.5;
const SCOOTER_DISTANCE: f32 = 500.0;
const SCOOTER_HEIGHT: f32 = 150.0;
const SUIT_INTERVAL: f32 = 2.0;
/// Look-ahead of the go-to's avoidance (m).
pub(super) const LOOK_AHEAD: f32 = 5.0;
const SCOOTER: &str = "scooter";
const BATTERY: &str = "mobilebattery";
const POWERED_SUIT: &str = "deepdivinglarge";
const SUIT_FUEL: &str = "divingsuitfuel";
/// The second slot of the powered suits holds the fuel.
const FUEL_SLOT: usize = 1;

/// Timers and choices of the swimming steps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Swim {
    /// The hole the bot swims through.
    pub gap: Option<Entity>,
    /// Time to the next hole search (s).
    pub gap_timer: f32,
    /// Rides a scooter.
    pub scooter: bool,
    scooter_timer: f32,
    suit_timer: f32,
    /// The running search for suit fuel.
    fuel_search: Option<u64>,
}

fn condition(world: &World, item: Entity) -> f32 {
    items::condition_pct(world, item)
}

/// Items of the top level of the character's inventory (nothing inside
/// other items).
fn own_items(world: &World, e: Entity) -> Vec<Entity> {
    items::inventory_items(world, e)
        .into_iter()
        .filter(|&i| {
            items::id_of(world, i)
                .and_then(|id| {
                    world
                        .get_resource::<crate::sim::inventory::Inventories>()?
                        .container_of(id)
                })
                .is_none()
        })
        .collect()
}

/// Puts an item into a free general slot of the character.
fn to_any_slot(world: &mut World, e: Entity, item: Entity) -> bool {
    to_slot(world, e, item, slot::ANY)
}

/// Puts an item into the given character slot when it may go there.
fn to_slot(world: &mut World, e: Entity, item: Entity, to: u32) -> bool {
    let (Some(cid), Some(iid)) = (items::id_of(world, e), items::id_of(world, item)) else {
        return false;
    };
    with_world_inventories(world, |s, f| {
        let Some(inv) = s.character_inventory(cid) else {
            return false;
        };
        f.def(iid).is_some_and(|d| d.allowed_slots().contains(&to))
            && s.put_auto(f, iid, inv, Some(cid), Some(&[to]), PutOptions::default())
    })
    .unwrap_or(false)
}

/// Lets go of a ladder (or another secondary item).
pub(super) fn release_secondary(world: &mut World, e: Entity) {
    let has = world
        .get::<crate::sim::interaction::Interactor>(e)
        .is_some_and(|s| s.secondary.is_some());
    if has {
        crate::sim::ai::nav::stop_climbing(world, e);
    }
}

impl GoTo {
    /// §15.2 step 2: a powered suit without power gets a new fuel rod from
    /// the inventory; without one it comes off (unless the pressure would
    /// kill) and the bot looks for fuel. Returns true when the go-to stops.
    pub(super) fn powered_suit(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        if self.swim.suit_timer > 0.0 {
            self.swim.suit_timer -= cx.dt;
            return self.swim.fuel_search.is_some_and(|u| o.has_sub(u));
        }
        self.swim.suit_timer = SUIT_INTERVAL * cx.rand(0.9, 1.1);
        let me = cx.me();
        let Some(suit) = items::worn(cx.world, me)
            .into_iter()
            .find(|&i| items::has_tag(cx.world, i, POWERED_SUIT))
        else {
            return false;
        };
        if powered(cx.world, suit) {
            return false;
        }
        let rod = items::inventory_items(cx.world, me)
            .into_iter()
            .filter(|&i| items::has_tag(cx.world, i, SUIT_FUEL) && condition(cx.world, i) >= 1.0)
            .max_by(|&a, &b| condition(cx.world, a).total_cmp(&condition(cx.world, b)));
        let friend = crate::sim::ai::hulls::teams_friendly(
            crate::sim::info::team_of(cx.world, me),
            abyssal_content::jobs::Team::Team1,
        );
        if let Some(rod) = rod {
            if friend {
                cx.say("dialog.exosuit.refuel", &[], 0.0, 10.0);
            }
            for i in items::contained(cx.world, suit) {
                if items::has_tag(cx.world, i, SUIT_FUEL) && condition(cx.world, i) <= 0.0 {
                    put_any(cx.world, me, i);
                }
            }
            put_in_slot(cx.world, me, suit, rod, FUEL_SLOT);
            return false;
        }
        if friend {
            cx.say("dialog.exosuit.outoffuel", &[], 0.0, 30.0);
        }
        let pressure = cx
            .body
            .hull
            .and_then(|h| cx.world.get::<HullState>(h))
            .is_none_or(|h| h.lethal > 0.0);
        if !pressure {
            items::drop_item(cx.world, me, suit);
            let uid = cx.uid();
            self.swim.fuel_search = Some(o.add_sub(
                Objective::new(
                    uid,
                    "getitem",
                    Kind::GetItem(Box::new(GetItem::tags(&[SUIT_FUEL], false))),
                ),
                false,
            ));
        }
        true
    }

    /// §15.2 step 11, `ai-pathfinding.md` §8.3: looks for a hole near the
    /// swimming bot and swims through it. Returns true while it does.
    pub(super) fn through_hole(&mut self, cx: &mut Cx<'_>, target: [f32; 2]) -> bool {
        let outside = cx.body.hull.is_none();
        let me = cx.body.world;
        let crossing = self.follow
            && self.crosses_hull(cx)
            && (target[0] - me[0]).hypot(target[1] - me[1]) < GAP_DISTANCE;
        if !outside && !crossing {
            self.swim.gap = None;
            return false;
        }
        if self.swim.gap_timer > 0.0 {
            self.swim.gap_timer -= cx.dt;
        } else {
            let target_sub = self.target_sub(cx);
            // Quirk: the "only in ruins" test is always true, so a valid
            // path always switches the search off.
            let search =
                (!outside || target_sub.is_some()) && !cx.brain.steering.has_valid_path(true, true);
            self.swim.gap = None;
            if search {
                self.swim.gap = self.find_hole(cx, target, target_sub);
                self.swim.gap_timer = GAP_INTERVAL * cx.rand(0.1, 1.1);
            }
        }
        let Some(gap) = self.swim.gap else {
            return false;
        };
        let flow = cx.world.get::<GapState>(gap).and_then(|g| g.flow_target);
        let to = flow.and_then(|h| {
            if self.follow {
                Some(target)
            } else {
                hull_world(cx.world, h)
            }
        });
        let dir = to.map(|p| [p[0] - me[0], p[1] - me[1]]);
        let Some(d) = dir.filter(|d| d[0].hypot(d[1]) > 0.0) else {
            self.swim.gap = None;
            return false;
        };
        if cx.brain.steering.indoor {
            cx.brain.steering.reset_path();
        }
        let l = d[0].hypot(d[1]);
        cx.brain.steering.manual(Vec2::new(d[0] / l, d[1] / l));
        cx.avoid(LOOK_AHEAD, 1.0);
        true
    }

    /// The followed character is on the other side of the hull.
    pub(super) fn crosses_hull(&self, cx: &Cx<'_>) -> bool {
        self.follow
            && match self.target {
                super::goto::GoToTarget::Entity(e) => cx
                    .world
                    .get::<Character>(e)
                    .is_some_and(|c| c.hull.is_none() != cx.body.hull.is_none()),
                super::goto::GoToTarget::World(_) => false,
            }
    }

    fn find_hole(
        &self,
        cx: &Cx<'_>,
        target: [f32; 2],
        target_sub: Option<usize>,
    ) -> Option<Entity> {
        let me = cx.body.world;
        let ahead = [target[0] - me[0], target[1] - me[1]];
        let mut best: Option<(f32, Entity)> = None;
        for &g in &cx.world.resource::<crate::sim::EntityOrder>().gaps {
            let Some(gap) = cx.world.get::<GapState>(g) else {
                continue;
            };
            if gap.open < 1.0 || gap.size() <= cx.body.min_gap() {
                continue;
            }
            if !self.follow && (gap.flow_target.is_none() || Some(gap.sub) != target_sub) {
                continue;
            }
            let Some(p) = gap_world(cx.world, g) else {
                continue;
            };
            let d = [p[0] - me[0], p[1] - me[1]];
            let far = d[0].hypot(d[1]);
            if d[0] * ahead[0] + d[1] * ahead[1] < 0.0 || far > GAP_DISTANCE {
                continue;
            }
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, g));
            }
        }
        let (_, gap) = best?;
        // Nothing may stand in the way; outer bodies of submarines do not
        // count.
        let space = cx.body.sub.or(cx.world.get::<GapState>(gap).map(|g| g.sub));
        let spaces = crate::sim::interaction::reach::Spaces::capture(cx.world);
        let from = spaces.to_solver(me, space);
        let to = spaces.to_solver(gap_world(cx.world, gap)?, space);
        rays::visibility(cx.world, from, to, false)
            .is_none()
            .then_some(gap)
    }

    /// §15.5: takes a carried scooter for a long way through water, changes
    /// its empty battery, puts it away when it is not needed.
    pub(super) fn check_scooter(&mut self, cx: &mut Cx<'_>, target: [f32; 2]) {
        if self.swim.scooter_timer > 0.0 {
            self.swim.scooter_timer -= cx.dt;
            return;
        }
        self.swim.scooter = false;
        self.swim.scooter_timer = SCOOTER_INTERVAL * cx.rand(0.9, 1.1);
        let me = cx.me();
        let d = [
            (target[0] - cx.body.world[0]).abs(),
            (target[1] - cx.body.world[1]).abs(),
        ];
        let copies = self.mimic
            && match self.target {
                super::goto::GoToTarget::Entity(e) => items::held(cx.world, e)
                    .into_iter()
                    .any(|i| items::matches(cx.world, i, SCOOTER) && condition(cx.world, i) > 0.0),
                super::goto::GoToTarget::World(_) => false,
            };
        let wanted = copies
            || if cx.body.hull.is_some() {
                d[0] > SCOOTER_DISTANCE || d[1] > SCOOTER_HEIGHT
            } else {
                d[0].hypot(d[1]) > SCOOTER_DISTANCE
            };
        let is_scooter = |w: &World, i: Entity| items::matches(w, i, SCOOTER);
        let charged = |w: &World, i: Entity| {
            items::contained(w, i)
                .into_iter()
                .any(|b| items::has_tag(w, b, BATTERY) && condition(w, b) > 1.0)
        };
        let spare = |w: &World| {
            own_items(w, me)
                .into_iter()
                .filter(|&i| items::has_tag(w, i, BATTERY) && condition(w, i) >= 1.0)
                .max_by(|&a, &b| condition(w, a).total_cmp(&condition(w, b)))
        };
        let mut scooter = items::held(cx.world, me)
            .into_iter()
            .find(|&i| is_scooter(cx.world, i));
        if scooter.is_none() && wanted {
            let carried: Vec<Entity> = items::inventory_items(cx.world, me)
                .into_iter()
                .filter(|&i| is_scooter(cx.world, i))
                .collect();
            let pick = carried
                .iter()
                .copied()
                .find(|&i| charged(cx.world, i))
                .or_else(|| spare(cx.world).and(carried.first().copied()));
            if let Some(pick) = pick
                && free_hands(cx.world, me)
                && items::take_and_equip(cx.world, me, pick, false)
            {
                scooter = Some(pick);
            }
        }
        let Some(scooter) = scooter.filter(|&s| items::in_hands(cx.world, me, s)) else {
            return;
        };
        if wanted {
            let empty = |w: &World| {
                !items::contained(w, scooter)
                    .into_iter()
                    .any(|i| condition(w, i) > 0.0)
            };
            self.swim.scooter = !empty(cx.world)
                || spare(cx.world).is_some_and(|battery| {
                    for i in items::contained(cx.world, scooter) {
                        to_any_slot(cx.world, me, i);
                    }
                    items::contain(cx.world, me, scooter, battery)
                });
        }
        if !self.swim.scooter {
            to_any_slot(cx.world, me, scooter);
        }
    }

    /// Rides the scooter toward a world point (§15.5).
    pub(super) fn ride(&self, cx: &mut Cx<'_>, to: [f32; 2]) {
        let me = cx.me();
        let holds = items::held(cx.world, me)
            .into_iter()
            .any(|i| items::matches(cx.world, i, SCOOTER));
        if !holds {
            return;
        }
        cx.brain.steering.reset();
        release_secondary(cx.world, me);
        let d = [to[0] - cx.body.world[0], to[1] - cx.body.world[1]];
        let l = d[0].hypot(d[1]);
        if l > 0.0 {
            let dir = Vec2::new(d[0] / l, d[1] / l);
            let close = self.distance(cx);
            let go = if cx.body.hull.is_none() && self.follow && l <= 1.5 * close {
                l > close && !facing(cx.world, me, dir)
            } else {
                true
            };
            if go {
                cx.brain.steering.manual(dir);
            }
        }
        aim_at(cx.world, me, to, true);
    }

    /// Out of the water: no hole, no scooter.
    pub(super) fn dry(&mut self) {
        self.swim.gap = None;
        self.swim.scooter = false;
        self.swim.scooter_timer = 0.0;
    }
}

/// The collider points along `dir`.
fn facing(world: &World, e: Entity, dir: Vec2) -> bool {
    let pose = world
        .get::<Ragdoll>(e)
        .and_then(|rd| rd.collider_pose(world.get_resource::<crate::sim::Physics>()?.0.solver()));
    pose.is_some_and(|p| dir.y * p.angle.cos() - dir.x * p.angle.sin() > 0.9)
}

/// Makes room in the hands; false when both hold something that fits
/// nowhere.
fn free_hands(world: &mut World, e: Entity) -> bool {
    let held = items::held(world, e);
    let full = held.len() >= 2
        || held.first().is_some_and(|&i| {
            // One item in both hands.
            items::id_of(world, i).is_some_and(|id| {
                world
                    .get_resource::<crate::sim::inventory::Inventories>()
                    .zip(items::id_of(world, e))
                    .is_some_and(|(s, c)| {
                        s.has_equipped(c, id, Some(slot::RIGHT_HAND))
                            && s.has_equipped(c, id, Some(slot::LEFT_HAND))
                    })
            })
        });
    !full
        || held
            .into_iter()
            .any(|i| to_any_slot(world, e, i) || to_slot(world, e, i, slot::BAG))
}

/// Puts an item into a slot of a container item's first inventory,
/// swapping what is there.
fn put_in_slot(world: &mut World, user: Entity, container: Entity, item: Entity, slot: usize) {
    let (Some(cid), Some(con), Some(iid)) = (
        items::id_of(world, user),
        items::id_of(world, container),
        items::id_of(world, item),
    ) else {
        return;
    };
    with_world_inventories(world, |s, f| {
        let Some(&inv) = s.owned_by(con).first() else {
            return;
        };
        let opts = PutOptions {
            user: Some(cid),
            ..PutOptions::default()
        };
        if !s.put_at(f, iid, inv, slot, opts) {
            s.put_auto(f, iid, inv, Some(cid), None, opts);
        }
    });
}

/// The suit's powered component has power (a suit without one counts as
/// powered).
fn powered(world: &World, suit: Entity) -> bool {
    let (Some(id), Some(net)) = (
        items::id_of(world, suit),
        world.get_resource::<crate::sim::power::PowerNet>(),
    ) else {
        return true;
    };
    net.first_device(id).is_none_or(|d| net.has_power(d))
}
