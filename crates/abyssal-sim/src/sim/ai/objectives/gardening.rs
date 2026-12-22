// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tending plants: watering, fertilizing, pulling out the dead ones.
//!
//! Rules: docs/specs/ai-objectives.md §17.8 (the loop is in
//! [`super::loops`]).

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, World};

use super::get_item::GetItem;
use super::goto::{EndFilter, GoTo, GoToTarget};
use super::operate::Operate;
use super::{aim_at, face, lerp, tasks};
use crate::sim::ai::manager::LOWEST_ORDER;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{Line, conduct, hulls, items, nav};
use crate::sim::gardening::planter::placed;
use crate::sim::gardening::{Plant, Planter, Tends};
use crate::sim::{LocalRect, SubIndex};

// Matches original behaviour: levels at which bots start and stop (§17.8).
const START: f32 = 0.5;
const ENOUGH: f32 = 0.75;
const INTERVAL: f32 = 5.0;
const DEVOTION: f32 = 10.0;
/// A plant with a higher too-dry threshold lives under water.
const SUBMERGED: f32 = 0.95;
/// How far above the planter the tool points (px).
const ABOVE: f32 = 10.0;

/// What a plant lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Water.
    Water,
    /// Fertilizer.
    Fertilizer,
}

impl Need {
    /// The tag of what helps, the line that says so and the one that says
    /// that it is missing.
    fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Water => (
                "wateringcan",
                "dialoggardening.waterplant",
                "dialoggardening.findwateringcan",
            ),
            Self::Fertilizer => (
                "fertilizer",
                "dialoggardening.fertilizeplant",
                "dialoggardening.findfertilizer",
            ),
        }
    }
}

/// How well a plant is supplied: 0 at its lower threshold, 1 at the upper.
fn level(planter: &Planter, plant: &Plant, need: Need) -> f32 {
    let [water, fertilizer] = planter.levels();
    let p = &plant.props;
    let (now, low, high) = match need {
        Need::Water => (water, p.too_dry, p.overwater),
        Need::Fertilizer => (fertilizer, p.underfertilized, p.overfertilized),
    };
    (now - low) / (high - low)
}

/// The plants of a planter in slot order.
fn plants(world: &World, planter: Entity) -> Vec<Entity> {
    world
        .get::<Planter>(planter)
        .map(|p| p.plants.iter().copied().flatten().collect())
        .unwrap_or_default()
}

/// How a bot's own plants are called.
fn plant_name(world: &World, seed: Entity) -> String {
    world
        .get::<Plant>(seed)
        .and_then(|p| p.def.plant_name.clone())
        .map_or_else(|| items::name_arg(world, seed), |n| format!("@{n}"))
}

fn say_about(cx: &mut Cx<'_>, line: &str, seed: Entity, key: &str, interval: f32) {
    let name = plant_name(cx.world, seed);
    cx.say_line(&Line {
        identifier: line,
        key: &format!("{line}{key}"),
        fallback: None,
        args: &[("plantname", name)],
        delay: 0.0,
        interval,
    });
}

/// How urgent a planter is.
pub fn urgency(cx: &mut Cx<'_>, planter: Entity) -> f32 {
    let mut most = 0.0f32;
    for seed in plants(cx.world, planter) {
        let (Some(pot), Some(plant)) = (
            cx.world.get::<Planter>(planter),
            cx.world.get::<Plant>(seed),
        ) else {
            continue;
        };
        if plant.decayed {
            return LOWEST_ORDER;
        }
        let levels = [Need::Water, Need::Fertilizer].map(|n| level(pot, plant, n));
        let submerged = plant.props.dryness_damage > 0.0 && plant.props.too_dry > SUBMERGED;
        let value = |l: f32| {
            if l < START {
                lerp(100.0, 0.0, ((l + 1.0) / (START + 1.0)).clamp(0.0, 1.0))
            } else {
                0.0
            }
        };
        if submerged && levels[0] < START {
            let kind = items::identifier(cx.world, seed).unwrap_or_default();
            say_about(cx, "dialoggardening.plantnotsubmerged", seed, &kind, 30.0);
        } else {
            most = most.max(value(levels[0]));
        }
        most = most.max(value(levels[1]));
    }
    most
}

/// The bot may tend this planter.
pub fn valid(world: &World, me: Entity, planter: Entity) -> bool {
    let mine = crate::sim::info::team_of(world, me);
    let Some(sub) = world.get::<SubIndex>(planter).map(|s| s.0) else {
        return false;
    };
    let kind = crate::sim::events::world::submarine_type(world, sub).unwrap_or_default();
    let player_crew = matches!(mine, Team::Team1 | Team::Team2);
    if player_crew && kind.to_ascii_lowercase().starts_with("outpost") {
        return false;
    }
    let team = conduct::sub_team(world, sub);
    (team == mine || team == Team::None)
        && placed(world, planter)
        && !plants(world, planter).is_empty()
        && conduct::subs_connected(world, conduct::sub_of(world, me), Some(sub))
        && !items::ignored_by_ai(world, planter)
        && nav::interactable(world, me, planter)
        && super::item_hull(world, planter).is_some_and(|h| {
            world
                .get::<crate::sim::fire::HullFires>(h)
                .is_none_or(|f| f.real.is_empty())
                && hulls::enemies_in(world, me, h).is_empty()
        })
}

/// Tends the plants of one planter.
#[derive(Debug, Clone, PartialEq)]
pub struct Tend {
    /// The planter.
    pub planter: Entity,
    /// It never ends (an order for one planter).
    pub repeat: bool,
    delay: f32,
    /// The dead plant it fetches.
    dead: Option<(u64, Entity)>,
    /// The tool it fetches.
    fetch: Option<u64>,
    /// The way to the planter, and what to say there.
    way: Option<(u64, Entity, Need)>,
    work: Option<u64>,
    done: bool,
}

impl Tend {
    /// An objective node.
    pub fn objective(uid: u64, planter: Entity, repeat: bool) -> Objective {
        Objective::new(uid, "gardening specific plant", Self::kind(planter, repeat))
    }

    /// The objective's kind.
    pub fn kind(planter: Entity, repeat: bool) -> Kind {
        Kind::Tend(Box::new(Self {
            planter,
            repeat,
            delay: INTERVAL,
            dead: None,
            fetch: None,
            way: None,
            work: None,
            done: false,
        }))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.dead = None;
        self.fetch = None;
        self.way = None;
        self.work = None;
        self.done = false;
    }

    /// Nothing is left to do.
    pub fn completed(&self) -> bool {
        self.done
    }

    /// Priority.
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if cx.world.get::<Planter>(self.planter).is_none() {
            o.abandon = true;
            return 0.0;
        }
        o.force_walk = true;
        urgency(cx, self.planter) * (o.devotion / DEVOTION).max(1.0)
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        self.delay -= cx.dt;
        if self.delay > 0.0 {
            cx.brain.steering.reset();
            return;
        }
        self.delay = INTERVAL;
        for seed in plants(cx.world, self.planter) {
            let (Some(pot), Some(plant)) = (
                cx.world.get::<Planter>(self.planter),
                cx.world.get::<Plant>(seed),
            ) else {
                continue;
            };
            let key = items::id_of(cx.world, seed).map_or_else(String::new, |i| i.0.to_string());
            if plant.decayed {
                say_about(cx, "dialoggardening.uproot", seed, &key, 10.0);
                let uid = cx.uid();
                let get = Kind::GetItem(Box::new(GetItem::specific(seed, false)));
                self.dead = Some((uid, seed));
                o.add_sub(Objective::new(uid, "getitem", get), false);
                return;
            }
            let need = [Need::Water, Need::Fertilizer]
                .into_iter()
                .find(|&n| level(pot, plant, n) < START);
            if let Some(need) = need {
                self.supply(o, cx, seed, need);
                return;
            }
        }
        self.done = !self.repeat;
    }

    fn supply(&mut self, o: &mut Objective, cx: &mut Cx<'_>, seed: Entity, need: Need) {
        let (tag, _, missing) = need.words();
        let me = cx.me();
        let tool = items::find_in_inventory(cx.world, me, &[tag])
            .and_then(|t| Some((t, tasks::repair_tool(cx.world, t)?)));
        let uid = cx.uid();
        let Some((tool, (k, range, barrel, _))) = tool else {
            cx.say(missing, &[], 0.0, 60.0);
            let get = Kind::GetItem(Box::new(GetItem::tags(&[tag], true)));
            self.fetch = Some(o.add_sub(Objective::new(uid, "getitem", get), false));
            return;
        };
        let close = tasks::reach(range, barrel, cx.body.arm) * 0.8;
        let at = [
            items::world_pos(cx.world, self.planter),
            Some(cx.body.world),
        ];
        let near = match at {
            [Some(a), Some(b)] => (a[0] - b[0]).hypot(a[1] - b[1]) <= close,
            _ => false,
        };
        if !near && self.way.is_none() {
            let mut g = GoTo::new(GoToTarget::Entity(self.planter), close);
            g.end_filter = EndFilter::NearItem(self.planter);
            g.force_walk = true;
            self.way = Some((uid, seed, need));
            o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false);
            return;
        }
        self.way = None;
        self.announce(cx, seed, need);
        let mut op = Operate::new(tool, "");
        op.component = Some(k);
        op.target = Some(self.planter);
        op.require_equip = true;
        self.work = Some(uid);
        o.add_sub(
            Objective::new(uid, "operateitem", Kind::Operate(Box::new(op))),
            false,
        );
    }

    fn announce(&self, cx: &mut Cx<'_>, seed: Entity, need: Need) {
        let key = items::id_of(cx.world, seed).map_or_else(String::new, |i| i.0.to_string());
        say_about(cx, need.words().1, seed, &key, 120.0);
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
        if let Some((_, seed)) = self.dead.take_if(|d| d.0 == uid) {
            if done && items::root_of(cx.world, seed) == cx.me() {
                crate::sim::weapons::spawn::remove_item(cx.world, seed);
            }
            self.done = done;
        } else if self.fetch.take_if(|f| *f == uid).is_some()
            || self.way.is_some_and(|w| w.0 == uid)
        {
            // At once.
            self.delay = 0.0;
        } else if self.work.take_if(|w| *w == uid).is_none() {
            return false;
        }
        if !done {
            self.way = None;
            o.abandon = true;
        }
        true
    }
}

/// The plants of the planter have enough of what the tool gives.
fn satisfied(world: &World, planter: Entity, need: Need) -> bool {
    let Some(pot) = world.get::<Planter>(planter) else {
        return true;
    };
    plants(world, planter)
        .into_iter()
        .filter_map(|s| world.get::<Plant>(s))
        .all(|p| p.decayed || level(pot, p, need) > ENOUGH)
}

impl Operate {
    /// Repair tool on a planter (§17.8). Returns whether it is done.
    pub(super) fn tend(&mut self, cx: &mut Cx<'_>, planter: Entity) -> bool {
        let me = cx.me();
        let Some((k, range, barrel, _)) = tasks::repair_tool(cx.world, self.item) else {
            return true;
        };
        let need = if items::matches(cx.world, self.item, Need::Water.words().0) {
            Need::Water
        } else {
            Need::Fertilizer
        };
        let (Some(p), Some(rect)) = (
            items::world_pos(cx.world, planter),
            cx.world.get::<LocalRect>(planter).map(|r| r.0),
        ) else {
            return true;
        };
        let reach = tasks::reach(range, barrel, cx.body.arm);
        let v = [p[0] - cx.body.aim[0], p[1] - cx.body.aim[1]];
        let dist = v[0].hypot(v[1]);
        cx.brain.steering.reset();
        if dist > 2.0 * reach || satisfied(cx.world, planter, need) {
            return true;
        }
        cx.brain.steering.reset_path();
        if !cx.body.climbing {
            let far = if cx.body.in_water { 0.5 } else { 0.75 };
            let dir = if dist > far * reach {
                1.0
            } else if dist < 0.25 * reach || v[0].abs() < 0.2 * reach {
                -1.0
            } else {
                0.0
            };
            if dir != 0.0 && dist > 0.0 {
                // Right above the planter any side will do.
                let x = if v[0] == 0.0 { 1.0 } else { v[0] / dist };
                let y = if cx.body.in_water { v[1] / dist } else { 0.0 };
                cx.brain
                    .steering
                    .manual(abyssal_physics::Vec2::new(dir * x, dir * y));
            }
        }
        if dist <= reach || cx.body.climbing {
            let swing = self.swing(cx.dt).sin() * rect.w as f32 / 2.0;
            let target = [p[0] + swing, p[1] + rect.h as f32 / 2.0 + ABOVE];
            aim_at(cx.world, me, target, true);
            face(cx.world, me, cx.body.world[0], p[0]);
            cx.world.entity_mut(me).insert(Tends {
                planter,
                tool: self.item,
            });
            crate::sim::repair_tool::use_by_character(cx.world, me, self.item, k);
            cx.world.entity_mut(me).remove::<Tends>();
        }
        satisfied(cx.world, planter, need)
    }
}

#[cfg(test)]
mod tests {
    use super::lerp;

    #[test]
    fn priorities_by_level() {
        let value = |l: f32| lerp(100.0, 0.0, ((l + 1.0) / 1.5).clamp(0.0, 1.0));
        assert_eq!(value(-1.0), 100.0);
        assert!((value(0.0) - 100.0 / 3.0).abs() < 1e-3);
        assert_eq!(value(0.5), 0.0);
    }
}
