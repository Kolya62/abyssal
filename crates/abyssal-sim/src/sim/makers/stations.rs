// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Workstations: who works where, and what the work asks of them.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §6, §7.

use std::sync::Arc;

use abyssal_content::home_harbor::makers::{Station, Wish, Work};
use abyssal_content::jobs::{Job, JobPrefab};
use bevy_ecs::prelude::{Component, Entity, World};

use super::{Book, Makers, look};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::items;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::objectives::get_item::{GetItem, ItemPriority};
use crate::sim::ai::objectives::goto::{GoTo, GoToTarget};
use crate::sim::ai::objectives::operate::Operate;
use crate::sim::ai::objectives::stowing;
use crate::sim::crew::{Order, OrderTarget};
use crate::sim::npcs::{InteractionType, OutpostNpc};

/// The order that keeps somebody at a workstation.
pub(crate) const ORDER: &str = "operateworkstation";
/// Seconds between two looks at what there is to do.
const LOOK: f32 = 10.0;
/// Seconds before a bot says again that it cannot find something.
const SAY_AGAIN: f32 = 60.0;

/// Somebody who works at a workstation.
#[derive(Component, Debug, Clone)]
pub(crate) struct Worker {
    station: Entity,
    part: usize,
    /// The job they have themselves; none: they do it here too.
    own_job: Option<Job>,
    /// Time until it is seen to that they have the order (s).
    order_in: f32,
}

/// Seconds after which somebody who gave up goes to work again (Abyssal:
/// the original leaves them idle until they are sent there anew).
const TRY_AGAIN: f32 = 30.0;

/// The clocks of the work, kept by the objective.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shift {
    look: f32,
    orders: f32,
}

/// The workstation part of an item.
fn part_of(world: &World, item: Entity) -> Option<(usize, &super::Maker)> {
    let all = world.get::<Makers>(item)?.0.iter().enumerate();
    { all }.find(|(_, m)| m.def.station().is_some())
}

/// The workstation of an item.
pub(crate) fn station_of(world: &World, item: Entity) -> Option<&Station> {
    part_of(world, item)?.1.def.station()
}

/// The item somebody works at.
pub(crate) fn station_item(world: &World, character: Entity) -> Option<Entity> {
    world.get::<Worker>(character).map(|w| w.station)
}

/// The mean skill of those who work there.
fn measure(world: &mut World, station: Entity, part: usize) {
    let Some(m) = world.get::<Makers>(station).and_then(|m| m.0.get(part)) else {
        return;
    };
    let Work::Station(s) = &m.def.work else {
        return;
    };
    let levels = m
        .workers
        .iter()
        .map(|&w| crate::sim::info::skill_level(world, w, &s.skill));
    let skill = if s.skill.is_empty() || m.workers.is_empty() {
        0.0
    } else {
        levels.sum::<f32>() / m.workers.len() as f32
    };
    if let Some(m) = world
        .get_mut::<Makers>(station)
        .as_mut()
        .and_then(|m| m.0.get_mut(part))
    {
        m.skill = skill;
    }
}

/// The same skills in another job.
fn job_as(prefab: Arc<JobPrefab>, own: &Job) -> Job {
    Job {
        prefab,
        variant: 0,
        skills: own.skills.clone(),
    }
}

/// Items a workstation makes somebody carry.
fn belongs(world: &World, item: Entity, s: &Station) -> bool {
    let named = s.wears.iter().chain(&s.wears_if_any);
    let carried = s.carries.iter().chain(&s.carries_if_any).map(|w| &w.item);
    named.chain(carried).any(|n| items::matches(world, item, n))
}

/// The tag of an outpost's manager.
const MANAGER: &str = "outpostmanager";

impl Simulation {
    /// The workstation somebody works at: its item and id.
    pub fn workplace(&self, character: EntityId) -> Option<(EntityId, i32)> {
        let world = self.world();
        let w = world.get::<Worker>(items::entity_of(world, character)?)?;
        let id = world.get::<Makers>(w.station)?.0.get(w.part)?.id;
        Some((items::id_of(world, w.station)?, id))
    }

    /// The item with the workstation `id`.
    pub fn workstation(&self, id: i32) -> Option<EntityId> {
        let world = self.world();
        let all = &world.get_resource::<Book>()?.items;
        let is = |e: &&Entity| part_of(world, **e).is_some_and(|(_, m)| m.id == id);
        items::id_of(world, *all.iter().find(is)?)
    }

    /// How many machines of a submarine are kept clean by who works there.
    pub fn machines_maintained(&self, sub: usize) -> i32 {
        let world = self.world();
        let Some(book) = world.get_resource::<Book>() else {
            return 0;
        };
        let here = |e: &&Entity| {
            let own = world.get::<crate::sim::SubIndex>(**e);
            own.is_some_and(|s| s.0 == sub)
        };
        let parts = book
            .items
            .iter()
            .filter(here)
            .filter_map(|&e| part_of(world, e));
        let staffed = parts.filter(|(_, m)| !m.workers.is_empty());
        staffed
            .filter_map(|(_, m)| m.def.station().map(|s| s.machines))
            .sum()
    }

    /// What the workstation `id` is.
    pub fn station_at(&self, id: i32) -> Option<&Station> {
        let world = self.world();
        station_of(world, items::entity_of(world, self.workstation(id)?)?)
    }

    /// The key of what somebody is called for their work, if they have one.
    pub fn work_title(&self, character: EntityId) -> Option<&str> {
        let world = self.world();
        let station = station_item(world, items::entity_of(world, character)?)?;
        let title = &station_of(world, station)?.title;
        (!title.is_empty()).then_some(title)
    }

    /// The job somebody has themselves, whatever they do at their
    /// workstation.
    pub fn own_job(&self, character: EntityId) -> Option<Job> {
        let world = self.world();
        let now = self.character_info(character)?.job.clone()?;
        let worker = world.get::<Worker>(items::entity_of(world, character)?);
        Some(match worker.and_then(|w| w.own_job.as_ref()) {
            Some(own) => Job {
                skills: now.skills,
                ..own.clone()
            },
            None => now,
        })
    }

    /// Puts somebody to work at a workstation, or takes them off with
    /// `None`. When it is full, who has been there longest goes. Returns
    /// who had to.
    pub fn set_workplace(
        &mut self,
        character: EntityId,
        station: Option<EntityId>,
    ) -> Option<EntityId> {
        let (e, item) = {
            let world = self.world();
            let item = station.and_then(|s| items::entity_of(world, s));
            (items::entity_of(world, character)?, item)
        };
        let now = self.world().get::<Worker>(e).map(|w| w.station);
        if now.is_some() && now == item {
            return None;
        }
        if now.is_some() {
            self.leave_station(character, e);
        }
        let item = item?;
        let mut displaced = None;
        let world = self.world();
        let (part, maker) = part_of(world, item)?;
        let station = maker.def.station()?.clone();
        if maker.workers.len() as i32 >= station.places.max(1)
            && let Some(first) = maker.workers.first().copied()
        {
            displaced = items::id_of(world, first);
        }
        if let Some(d) = displaced {
            self.set_workplace(d, None);
        }
        self.take_station(character, e, item, part, &station);
        displaced
    }

    fn take_station(
        &mut self,
        character: EntityId,
        e: Entity,
        item: Entity,
        part: usize,
        station: &Station,
    ) {
        // Another job for the time being, with the skills they have.
        let mut own_job = None;
        let job = self.crew_content().jobs.get(&station.job).cloned();
        if let (Some(job), Some(mut info)) = (job, self.character_info(character).cloned())
            && let Some(own) = info.job.take()
        {
            info.job = Some(job_as(job, &own));
            own_job = Some(own);
            self.set_character_info(character, info);
        }
        let world = self.world_mut();
        world.entity_mut(e).insert(Worker {
            station: item,
            part,
            own_job,
            order_in: 0.0,
        });
        if let Some(m) = world
            .get_mut::<Makers>(item)
            .as_mut()
            .and_then(|m| m.0.get_mut(part))
        {
            m.workers.push(e);
        }
        measure(world, item, part);
        crate::sim::ai::controller::begin_anew(world, e);
        // Who talks to them finds a window (events come from outside).
        let kind = InteractionType::parse(&station.window);
        // The events of the base game look for the manager by this tag.
        if let Some((_, tag)) = station.talk.as_ref().filter(|t| t.1 == MANAGER)
            && let Some(mut n) = world.get_mut::<OutpostNpc>(e)
            && !n.tags.contains(tag)
        {
            n.tags.push(tag.clone());
        }
        if station.talk.is_none()
            && let Some(mut n) = world.get_mut::<OutpostNpc>(e)
        {
            n.service = kind;
            // All of them are the key of the shop.
            n.merchant = station.store.join(";");
            n.store_identifiers.clone_from(&station.store);
        }
        let hull = crate::sim::ai::objectives::item_hull(world, item);
        if station.desk <= 0.0 {
            crate::sim::ai::controller::stay_in(world, e, hull);
        }
        look(world, item, part);
    }

    /// The keys of the shops that people keep at their workstations.
    pub fn workstation_shops(&self) -> Vec<String> {
        let world = self.world();
        let mut out: Vec<String> = Vec::new();
        for &e in &world.resource::<crate::sim::EntityOrder>().characters {
            let works = world.get::<Worker>(e).is_some();
            let npc = world
                .get::<OutpostNpc>(e)
                .filter(|n| works && !n.merchant.is_empty());
            let key = npc.map(|n| n.merchant.clone());
            out.extend(key.filter(|k| !out.contains(k)));
        }
        out
    }

    /// Who has a workplace gets the order to be there.
    pub(crate) fn send_to_work(&mut self) {
        let world = self.world_mut();
        let prefab = world
            .get_resource::<crate::sim::crew::CrewState>()
            .and_then(|c| c.prefabs.get(ORDER).cloned());
        // The orders come with the client.
        let Some(prefab) = prefab else { return };
        let mut due = Vec::new();
        let mut workers = world.query::<(Entity, &mut Worker)>();
        for (e, mut w) in workers.iter_mut(world) {
            w.order_in -= crate::sim::clock::STEP as f32;
            if w.order_in <= 0.0 {
                w.order_in = TRY_AGAIN;
                due.push((e, w.station));
            }
        }
        for (e, station) in due {
            let world = self.world();
            let ids = items::id_of(world, e).zip(items::id_of(world, station));
            let Some((who, station)) = ids else { continue };
            let has = |o: &Order| o.identifier() == ORDER;
            if !self.character_orders(who).iter().any(has) {
                let mut order = Order::new(prefab.clone());
                order.target = OrderTarget::Entity(station);
                self.set_character_order(who, order, true);
            }
        }
    }

    fn leave_station(&mut self, character: EntityId, e: Entity) {
        let Some(worker) = self.world_mut().entity_mut(e).take::<Worker>() else {
            return;
        };
        let world = self.world_mut();
        let station = part_of(world, worker.station).and_then(|(_, m)| m.def.station().cloned());
        if let Some(m) = { world.get_mut::<Makers>(worker.station) }
            .as_mut()
            .and_then(|m| m.0.get_mut(worker.part))
        {
            m.workers.retain(|w| *w != e);
        }
        measure(world, worker.station, worker.part);
        if let Some(mut n) = world.get_mut::<OutpostNpc>(e) {
            n.service = InteractionType::None;
            n.tags.retain(|t| t != MANAGER);
            n.merchant.clear();
            n.store_identifiers.clear();
        }
        look(world, worker.station, worker.part);
        if let Some(own) = worker.own_job
            && let Some(mut info) = self.character_info(character).cloned()
        {
            let skills = info.job.take().map_or_else(Vec::new, |j| j.skills);
            info.job = Some(Job { skills, ..own });
            self.set_character_info(character, info);
        }
        self.clear_orders(character);
        let world = self.world_mut();
        crate::sim::ai::controller::stay_in(world, e, None);
        crate::sim::ai::controller::begin_anew(world, e);
        // What the work needed goes back to its place.
        if let Some(s) = station {
            let theirs = items::inventory_items(world, e);
            let back: Vec<Entity> = theirs
                .into_iter()
                .filter(|&i| belongs(world, i, &s))
                .collect();
            crate::sim::ai::controller::put_back(world, e, &back);
        }
    }
}

/// Somebody died or is gone.
pub(super) fn forget_dead(world: &mut World) {
    let gone = |world: &World, e: Entity| {
        world
            .get::<crate::sim::characters::Character>(e)
            .is_none_or(|c| !c.alive || c.removed)
    };
    for item in world.resource::<Book>().items.clone() {
        let Some((part, m)) = part_of(world, item) else {
            continue;
        };
        if !m.workers.iter().any(|&w| gone(world, w)) {
            continue;
        }
        let stay: Vec<Entity> = { m.workers.iter().copied() }
            .filter(|&w| !gone(world, w))
            .collect();
        if let Some(m) = world
            .get_mut::<Makers>(item)
            .as_mut()
            .and_then(|m| m.0.get_mut(part))
        {
            m.workers = stay;
        }
        measure(world, item, part);
        look(world, item, part);
    }
}

// ---- the work --------------------------------------------------------------------------------

/// One moment of the work, when there is nothing to fetch or to do
/// elsewhere.
pub(crate) fn work(shift: &mut Shift, o: &mut Objective, cx: &mut Cx<'_>, item: Entity) {
    let Some(station) = station_of(cx.world, item).cloned() else {
        return;
    };
    let s = &station;
    if s.orders_every > 0.0 {
        shift.orders -= cx.dt;
        if shift.orders <= 0.0 {
            shift.orders = s.orders_every;
            if carry(o, cx, s, false) && wear(o, cx, s, false) {
                carry(o, cx, s, true);
                wear(o, cx, s, true);
                give_orders(o, cx, item, s);
            }
        }
    }
    shift.look -= cx.dt;
    if shift.look > 0.0 {
        return;
    }
    shift.look = LOOK;
    if let Some((part, _)) = part_of(cx.world, item) {
        look(cx.world, item, part);
    }
    let me = cx.me();
    for i in items::inventory_items(cx.world, me) {
        let percent = items::condition_pct(cx.world, i);
        let unwanted = |w: &Wish| items::matches(cx.world, i, &w.item) && w.is_met(percent);
        if s.drops.iter().any(unwanted) {
            items::drop_item(cx.world, me, i);
            stowing::store(cx, i);
        }
    }
    let (carried, worn) = (carry(o, cx, s, false), wear(o, cx, s, false));
    carry(o, cx, s, true);
    wear(o, cx, s, true);
    if carried && worn {
        if s.desk > 0.0 && !has_goto(o, item) {
            let mut g = GoTo::new(GoToTarget::Entity(item), s.desk.max(50.0));
            g.repeat = true;
            let uid = cx.uid();
            o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false);
        }
        if s.orders_every <= 0.0 {
            give_orders(o, cx, item, s);
        }
    }
    operate_others(o, cx, s);
}

fn has_goto(o: &Objective, item: Entity) -> bool {
    let to =
        |s: &Objective| matches!(&s.kind, Kind::GoTo(g) if g.target == GoToTarget::Entity(item));
    o.subs.iter().any(to)
}

fn searches(o: &Objective, name: &str) -> bool {
    let same = |g: &GetItem| g.tags.iter().any(|t| t.eq_ignore_ascii_case(name));
    let is = |s: &Objective| matches!(&s.kind, Kind::GetItem(g) if same(g));
    o.subs.iter().any(is)
}

/// Everything to wear or hold is worn or held; else they look for it.
fn wear(o: &mut Objective, cx: &mut Cx<'_>, s: &Station, if_any: bool) -> bool {
    let me = cx.me();
    let mut all = true;
    let list = if if_any { &s.wears_if_any } else { &s.wears };
    for name in list {
        let named = |w: &World, i: Entity| items::matches(w, i, name);
        let on = { items::worn(cx.world, me).into_iter() }
            .chain(items::held(cx.world, me))
            .any(|i| named(cx.world, i));
        if on {
            continue;
        }
        let has =
            { items::inventory_items(cx.world, me).into_iter() }.find(|&i| named(cx.world, i));
        if let Some(i) = has
            && items::take_and_equip(cx.world, me, i, true)
        {
            continue;
        }
        all = false;
        if !searches(o, name) {
            let mut g = GetItem::tags(&[name], true);
            g.wear = true;
            say_if_missing(&mut g, if_any, &s.nothing_to_wear);
            let uid = cx.uid();
            o.add_sub(
                Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
                false,
            );
        }
    }
    all
}

/// Everything to carry is in the pockets, whole enough; else they look for
/// the first thing that is not.
fn carry(o: &mut Objective, cx: &mut Cx<'_>, s: &Station, if_any: bool) -> bool {
    let me = cx.me();
    let list = if if_any {
        &s.carries_if_any
    } else {
        &s.carries
    };
    for w in list {
        let will_do = |i: &Entity| {
            items::matches(cx.world, *i, &w.item) && w.is_met(items::condition_pct(cx.world, *i))
        };
        if items::inventory_items(cx.world, me).iter().any(will_do) {
            continue;
        }
        if !searches(o, &w.item) {
            let mut g = GetItem::tags(&[&w.item], false);
            g.condition = w.condition;
            say_if_missing(&mut g, if_any, &s.nothing_to_carry);
            let uid = cx.uid();
            o.add_sub(
                Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
                false,
            );
        }
        return false;
    }
    true
}

fn say_if_missing(g: &mut GetItem, if_any: bool, line: &str) {
    if !if_any && !line.is_empty() {
        g.speak = true;
        g.missing_line = Some((line.to_owned(), SAY_AGAIN));
    }
}

/// The orders that belong to the work, and what is brought to the station.
fn give_orders(o: &mut Objective, cx: &mut Cx<'_>, item: Entity, s: &Station) {
    let busy = !matches!(
        cx.orders.current_identifier.as_str(),
        "idle" | "operate item" | ORDER
    );
    if s.orders_when_idle && busy {
        return;
    }
    let prefabs = cx.world.get_resource::<crate::sim::crew::CrewState>();
    let prefabs = prefabs.map(|c| c.prefabs.clone());
    for id in &s.orders {
        let Some(prefab) = prefabs.as_ref().and_then(|p| p.get(id)).cloned() else {
            tracing::warn!("workstation: no order \"{id}\"");
            continue;
        };
        let mut order = Order::new(prefab);
        order.target = { cx.body.hull }
            .and_then(|h| items::id_of(cx.world, h))
            .map_or(OrderTarget::None, OrderTarget::Entity);
        let Some(mut sub) = crate::sim::ai::manager::order_objective(cx, &order, 1.0) else {
            continue;
        };
        // They look for the best weapon there is, and do not complain when
        // they have it already.
        if id.eq_ignore_ascii_case("findweapon")
            && let Kind::Prepare(p) = &mut sub.kind
        {
            p.only_better();
        }
        o.add_sub(sub, true);
    }
    let mut seen: Vec<&String> = Vec::new();
    for name in &s.brings {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let count = s.brings.iter().filter(|n| *n == name).count();
        let inside = items::contained(cx.world, item);
        let there = inside
            .iter()
            .filter(|&&i| items::matches(cx.world, i, name));
        if there.count() >= count || searches(o, name) {
            continue;
        }
        let mut g = GetItem::tags(&[name], false);
        g.contain_into = Some(item);
        g.count = count;
        g.new_items_only = true;
        g.item_priority = ItemPriority::None;
        g.ignored_containers = items::item_tags(cx.world, item);
        let uid = cx.uid();
        o.add_sub(
            Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
            false,
        );
    }
}

/// Other devices the work includes.
fn operate_others(o: &mut Objective, cx: &mut Cx<'_>, s: &Station) {
    let (names, parts) = &s.operates;
    let Some(sub) = cx
        .body
        .sub
        .filter(|_| !names.is_empty() && !parts.is_empty())
    else {
        return;
    };
    for i in cx.world.resource::<crate::sim::EntityOrder>().items.clone() {
        let own = crate::sim::ai::conduct::sub_of(cx.world, i);
        if !names.iter().any(|n| items::matches(cx.world, i, n))
            || !crate::sim::ai::conduct::subs_connected(cx.world, own, Some(sub))
            || !crate::sim::ai::nav::interactable(cx.world, cx.me(), i)
        {
            continue;
        }
        let same = |x: &Objective| matches!(&x.kind, Kind::Operate(p) if p.item == i);
        if !o.subs.iter().any(same) {
            let uid = cx.uid();
            let kind = Kind::Operate(Box::new(Operate::new(i, "")));
            o.add_sub(Objective::new(uid, "operate item", kind), false);
        }
    }
}
