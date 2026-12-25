// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Operating a turret from its periscope: power, ammunition, aiming and the
//! trigger, and what the gunner says meanwhile.
//!
//! Rules: docs/specs/ai-objectives.md §5.5. What the turret sees and whether
//! a shot is safe: `crate::sim::weapons::gunner`.

use abyssal_core::collections::HashSet;

use bevy_ecs::prelude::{Entity, Resource, World};

use super::get_item::{GetItem, ItemPriority};
use super::operate::Operate;
use super::tasks::{RepairItem, repair_success, repair_target_valid};
use super::{aim_at, operate};
use crate::sim::ai::nav::interactable;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{Line, conduct, items};
use crate::sim::characters::Character;
use crate::sim::weapons::gunner;

// Matches original behaviour: `ai-objectives.md` §5.5.
/// A bot better than this repairs a broken battery itself.
const REPAIR_FIRST: f32 = 0.4;
/// Batteries that recharge slower than this fraction get turned up.
const SLOW_RECHARGE: f32 = 0.4;
/// Seconds after a load before ammunition may appear from nothing again.
const SPAWN_PAUSE: f64 = 60.0;
/// Below this many boxes the gunner says it runs low.
const LOW: usize = 3;

/// Species the player's crew has met (it names them, else it says that it
/// does not know what comes).
#[derive(Resource, Debug, Default, Clone)]
pub struct Encounters {
    /// Met at any time.
    pub known: HashSet<String>,
    /// Met for the first time in this round.
    pub recent: HashSet<String>,
    /// Killed at any time.
    pub killed: HashSet<String>,
}

impl Encounters {
    /// The player's side meets a species.
    pub fn meet(&mut self, species: &str) {
        let species = species.to_lowercase();
        if species != "human" && self.known.insert(species.clone()) {
            self.recent.insert(species);
        }
    }
}

/// The player's side fought with somebody (`ai-human.md` §12.5): it hurt
/// `other` or was hurt by it.
pub(crate) fn fought(world: &mut World, a: Entity, b: Entity) {
    for (us, other) in [(a, b), (b, a)] {
        if !crate::sim::pvp::plays(world, crate::sim::info::team_of(world, us)) {
            continue;
        }
        let species = world.get::<Character>(other).map(|c| c.species.clone());
        if let (Some(s), Some(mut e)) = (species, world.get_resource_mut::<Encounters>()) {
            e.meet(&s);
        }
    }
}

/// The player's side killed somebody.
pub(crate) fn killed(world: &mut World, killer: Entity, victim: Entity) {
    if !crate::sim::pvp::plays(world, crate::sim::info::team_of(world, killer)) {
        return;
    }
    let species = world.get::<Character>(victim).map(|c| c.species.clone());
    if let (Some(s), Some(mut e)) = (species, world.get_resource_mut::<Encounters>()) {
        e.meet(&s);
        e.killed.insert(s.to_lowercase());
    }
}

/// What an operate objective remembers about loading.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loading {
    /// The running load.
    pub(super) child: Option<u64>,
    container: Option<Entity>,
    /// No ammunition from nothing before this time (s).
    no_spawn: f64,
}

fn repair(o: &mut Objective, cx: &mut Cx<'_>, item: Entity) {
    let uid = cx.uid();
    o.add_sub(
        Objective::new(
            uid,
            "repairitem",
            Kind::RepairItem(Box::new(RepairItem::new(item, true))),
        ),
        false,
    );
}

pub(super) fn now(world: &World) -> f64 {
    world.resource::<crate::sim::TickCount>().0 as f64 * crate::sim::STEP
}

/// Whether ammunition appears from nothing: for the outpost's own people in
/// an outpost level.
fn endless(cx: &Cx<'_>) -> bool {
    !cx.on_player_team()
        && cx
            .world
            .get_resource::<crate::sim::npcs::NpcState>()
            .is_some_and(|n| n.outpost_level)
        && cx
            .body
            .sub
            .and_then(|s| {
                let access = cx.world.get_resource::<crate::sim::info::SubAccess>()?;
                access.0.get(s).map(|i| i.outpost)
            })
            .unwrap_or(false)
        && cx.body.sub.is_some_and(|s| {
            conduct::sub_team(cx.world, s) == crate::sim::info::team_of(cx.world, cx.me())
        })
}

impl Operate {
    /// One tick at the periscope; true when there is nothing more to do.
    pub(super) fn gun(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        let (me, turret) = (cx.me(), self.item);
        crate::sim::weapons::turret::take_seat(cx.world, turret, me);
        self.report_kill(cx);
        let Some((mut ready, keep)) = gunner::readiness(cx.world, turret) else {
            return true;
        };
        if !ready
            && !keep
            && let Some(done) = self.power(o, cx)
        {
            return done;
        }
        if gunner::ammunition(cx.world, turret) == 0
            && !keep
            && let Some(done) = self.load(o, cx)
        {
            return done;
        }
        let Some(aim) = gunner::aim(cx.world, turret, me) else {
            return false;
        };
        o.force();
        self.announce(cx, &aim);
        if aim.too_close {
            cx.say("DialogTargetTooClose", &[], 0.0, 30.0);
            ready = false;
        }
        let fire = ready && aim.on_target && aim.clear;
        aim_at(cx.world, me, aim.at, fire);
        if fire && cx.on_player_team() {
            cx.say("DialogFireTurret", &[], 0.0, 30.0);
        }
        false
    }

    /// Step 1: the enemy it shot at is dead.
    fn report_kill(&mut self, cx: &mut Cx<'_>) {
        let Some(t) = cx.brain.ai_target else {
            return;
        };
        let Some(ch) = cx.world.get::<Character>(t).filter(|c| !c.alive) else {
            return;
        };
        let key = format!("killedtarget{}", ch.id.0);
        let killer = conduct::killer_of(cx.world, t);
        if killer.is_none_or(|k| k == cx.me()) {
            cx.say_line(&Line {
                identifier: "DialogTurretTargetDead",
                key: &key,
                fallback: None,
                args: &[],
                delay: 0.0,
                interval: 5.0,
            });
        }
        cx.brain.ai_target = None;
    }

    /// Step 3: the batteries. `Some(done)` ends the tick.
    fn power(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> Option<bool> {
        let me = cx.me();
        let mut weakest: Option<gunner::Feed> = None;
        for f in gunner::feeds(cx.world, self.item) {
            if !interactable(cx.world, me, f.item) {
                continue;
            }
            if weakest.is_none_or(|w| f.charge < w.charge) {
                weakest = Some(f);
            }
            let sub = conduct::sub_of(cx.world, f.item);
            if items::condition_pct(cx.world, f.item) <= 0.0
                && sub.is_some_and(|s| repair_target_valid(cx.world, me, s, f.item, None, false))
            {
                if repair_success(cx.world, me, f.item) > REPAIR_FIRST {
                    repair(o, cx, f.item);
                    return Some(false);
                }
                cx.say("DialogSupercapacitorIsBroken", &[], 0.0, 30.0);
            }
        }
        let Some(b) = weakest else {
            return Some(true);
        };
        if b.recharge < SLOW_RECHARGE {
            let uid = cx.uid();
            let mut op = Operate::new(b.item, "");
            op.override_control = true;
            o.add_sub(
                Objective::new(uid, "operateitem", Kind::Operate(Box::new(op))),
                false,
            );
            return Some(false);
        }
        if b.charge <= 0.0 && items::condition_pct(cx.world, b.item) > 0.0 {
            cx.say("DialogTurretHasNoPower", &[], 0.0, 30.0);
        }
        None
    }

    /// Step 4: an empty turret. `Some(done)` ends the tick.
    fn load(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> Option<bool> {
        let me = cx.me();
        let turret = items::name_arg(cx.world, self.item);
        let container = gunner::loaders(cx.world, self.item)
            .into_iter()
            .find(|l| interactable(cx.world, me, *l) && !cx.brain.ignored_items.contains(l));
        let kinds = container
            .map(|c| gunner::accepts(cx.world, c))
            .unwrap_or_default();
        let (Some(container), false) = (container, kinds.is_empty()) else {
            if cx.on_player_team() {
                cx.say("DialogCannotLoadTurret", &[("itemname", turret)], 0.0, 30.0);
            }
            return Some(true);
        };
        if o.subs.is_empty() {
            let tags: Vec<&str> = kinds.iter().map(String::as_str).collect();
            let mut g = GetItem::tags(&tags, true);
            g.contain_into = Some(container);
            g.ignored_containers = items::identifier(cx.world, container).into_iter().collect();
            g.item_priority = ItemPriority::Fetch { container };
            g.spawn_if_missing = endless(cx) && now(cx.world) > self.loading.no_spawn;
            let uid = cx.uid();
            self.loading.container = Some(container);
            self.loading.child = Some(o.add_sub(
                Objective::new(uid, "containitem", Kind::GetItem(Box::new(g))),
                false,
            ));
            if cx.on_player_team() {
                cx.say("DialogLoadTurret", &[("itemname", turret)], 0.0, 30.0);
            }
        }
        Some(false)
    }

    /// The load ended: says how much ammunition is left aboard; a loader
    /// nothing could be found for is left alone for a while.
    pub(super) fn loaded(&mut self, cx: &mut Cx<'_>, done: bool) {
        self.loading.child = None;
        self.loading.no_spawn = now(cx.world) + SPAWN_PAUSE;
        let Some(c) = self.loading.container else {
            return;
        };
        if !done && !cx.brain.ignored_items.contains(&c) {
            cx.brain.ignored_items.push(c);
        }
        let team = crate::sim::info::team_of(cx.world, cx.me());
        let main = crate::sim::pvp::home_of(cx.world, team);
        if !cx.on_player_team() || cx.body.sub.is_none() || cx.body.sub != main {
            return;
        }
        let kind = gunner::accepts(cx.world, c)
            .into_iter()
            .next()
            .unwrap_or_else(|| "ammobox".to_owned());
        let left = cx
            .world
            .resource::<crate::sim::EntityOrder>()
            .items
            .iter()
            .filter(|&&i| {
                conduct::sub_of(cx.world, i) == main
                    && items::has_tag(cx.world, i, &kind)
                    && cx
                        .world
                        .get::<crate::sim::ItemCondition>(i)
                        .is_some_and(|c| c.value > 1.0)
            })
            .count();
        let (name, fallback) = match left {
            0 => (format!("DialogOutOf{kind}"), Some("DialogOutOfTurretAmmo")),
            n if n < LOW => (format!("DialogLowOn{kind}"), None),
            _ => return,
        };
        cx.say_line(&Line {
            identifier: &name,
            key: "outofammo",
            fallback,
            args: &[],
            delay: 0.0,
            interval: 30.0,
        });
    }

    /// Leaving a turret half loaded drops the ammunition in hand.
    pub(super) fn drop_ammunition(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let Some(uid) = self.loading.child else {
            return;
        };
        let item = o
            .subs
            .iter()
            .find(|s| s.uid == uid)
            .and_then(|s| match &s.kind {
                Kind::GetItem(g) if !g.done => g.target,
                _ => None,
            });
        if let Some(i) = item.filter(|&i| items::owns(cx.world, cx.me(), i)) {
            items::drop_item(cx.world, cx.me(), i);
        }
    }

    /// Step 6: what the gunner says about a new target.
    fn announce(&mut self, cx: &mut Cx<'_>, aim: &gunner::Aim) {
        if let Some(enemy) = aim.enemy.filter(|e| cx.brain.ai_target != Some(*e)) {
            if cx.on_player_team() {
                self.name_target(cx, aim, enemy);
            }
            cx.brain.ai_target = Some(enemy);
        } else if aim.spire && cx.on_player_team() {
            cx.say("DialogIceSpireSpotted", &[], 0.0, 60.0);
        }
    }

    fn name_target(&self, cx: &mut Cx<'_>, aim: &gunner::Aim, enemy: Entity) {
        let Some(species) = cx
            .world
            .get::<Character>(enemy)
            .map(|c| c.species.to_lowercase())
        else {
            return;
        };
        let human = species == "human";
        let (known, recent) = cx
            .world
            .get_resource::<Encounters>()
            .map_or((false, false), |e| {
                (e.known.contains(&species), e.recent.contains(&species))
            });
        let first = cx.brain.ai_target.is_none() && !aim.had_target;
        if first && (recent || human) {
            cx.say("DialogNewTargetSpotted", &[], 0.0, 30.0);
        } else if first && known {
            let name = format!("@character.{species}");
            cx.say(
                "DialogIdentifiedTargetSpotted",
                &[("speciesname", name)],
                0.0,
                30.0,
            );
        } else if first || (!human && !known) {
            cx.say("DialogUnidentifiedTargetSpotted", &[], 0.0, 5.0);
        }
        if let Some(mut e) = cx.world.get_resource_mut::<Encounters>() {
            e.meet(&species);
        }
    }
}

/// The operate objective of a turret order; `None` when nobody can work the
/// turret.
pub fn man(cx: &Cx<'_>, turret: Entity, tags: &[String]) -> Option<Operate> {
    let mut op = Operate::new(turret, "");
    op.controller = operate::find_controller(cx.world, turret, tags);
    op.repeat = true;
    if let Some(c) = op.controller {
        return interactable(cx.world, cx.me(), c).then_some(op);
    }
    None
}

impl crate::sim::Simulation {
    /// The species the crew knows from earlier sessions.
    pub fn set_known_creatures(&mut self, species: impl IntoIterator<Item = String>) {
        let known = species.into_iter().map(|s| s.to_lowercase()).collect();
        self.world_mut().insert_resource(Encounters {
            known,
            ..Encounters::default()
        });
    }

    /// The species the crew has met and those it killed in this round, in no
    /// order; `None` when there are not more of them than `seen`.
    pub fn known_creatures(&self, seen: (usize, usize)) -> Option<(Vec<String>, Vec<String>)> {
        let e = self.world().get_resource::<Encounters>()?;
        ((e.known.len(), e.killed.len()) != seen).then(|| {
            (
                e.known.iter().cloned().collect(),
                e.killed.iter().cloned().collect(),
            )
        })
    }
}
