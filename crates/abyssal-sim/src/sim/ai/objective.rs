// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The objective framework: per-objective state and switches, the
//! check/act order with subobjectives, completion, abandoning, reset,
//! devotion and the subobjective helpers.
//!
//! Rules: docs/specs/ai-human.md §9 (objectives), §10 (loops: the
//! framework part lives in `objectives::loops`).
//!
//! Design: an objective is a node with common [`Objective`] fields and a
//! [`Kind`] carrying the type's own state. Type code receives the node with
//! its kind taken out ([`Kind::Taken`]) so it can edit the node's
//! subobjectives while holding its own state. Callbacks of the original
//! (completed/abandoned handlers of a child) are the parent type's
//! [`on_child_done`] that runs when the state check removes the child.

use bevy_ecs::prelude::{Entity, World};

use super::body::Body;
use super::brain::Brain;
use super::nav::{Nav, SeekOptions};
use super::objectives::{
    combat::Combat,
    diving::{FindDivingGear, MoveItem},
    get_item::GetItem,
    goto::GoTo,
    idle::Idle,
    loops::LoopObj,
    operate::Operate,
    safety::FindSafety,
    tasks::ExtinguishFire,
    tasks::FixLeak,
    tasks::RepairItem,
};
use super::pathfinder::Graph;
use super::summary::Summary;
use crate::EntityId;

// Matches original behaviour: devotion (ai-human.md §9.3, §11.2).
const DEVOTION_RATE: f32 = 5.0;
const MAX_DEVOTION: f32 = 10.0;

/// The context of one bot's decision.
pub struct Cx<'a> {
    /// The world.
    pub world: &'a mut World,
    /// The bot's body this decision.
    pub body: Body,
    /// The controller state (without the objective manager).
    pub brain: &'a mut Brain,
    /// The waypoint graph.
    pub graph: &'a Graph,
    /// Other bots' summaries (crew cooperation rules).
    pub others: &'a [Summary],
    /// Facts about the bot's orders.
    pub orders: &'a OrderFacts,
    /// Tick length.
    pub dt: f32,
    /// Next objective uid.
    pub uids: &'a mut u64,
}

/// What objectives may ask about the manager's orders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderFacts {
    /// Identifiers (and options) of the current orders.
    pub orders: Vec<(String, String)>,
    /// The current order's identifier (if the current objective is an
    /// order).
    pub current_order: Option<String>,
    /// The bot has any order.
    pub has_orders: bool,
    /// The current objective ignores unsafe hulls.
    pub current_ignores_unsafe: bool,
    /// The identifier of the current objective.
    pub current_identifier: String,
    /// Current priority.
    pub current_priority: f32,
}

impl OrderFacts {
    /// Has an order with this identifier.
    pub fn has(&self, identifier: &str) -> bool {
        self.orders.iter().any(|(i, _)| i == identifier)
    }
}

impl Cx<'_> {
    /// A new objective uid.
    pub fn uid(&mut self) -> u64 {
        *self.uids += 1;
        *self.uids
    }

    /// The navigation context.
    pub fn nav(&mut self) -> Nav<'_> {
        Nav {
            world: self.world,
            body: &self.body,
            steering: &mut self.brain.steering,
            graph: self.graph,
            visible: &self.brain.visible,
            priority: 1.0,
        }
    }

    /// An unsynced U(a, b) draw.
    pub fn rand(&mut self, a: f32, b: f32) -> f32 {
        super::nav::rand(self.world, a, b)
    }

    /// Queues a speech line (`chat.md` §4.2 through the client).
    pub fn say(&mut self, identifier: &str, args: &[(&str, String)], delay: f32, interval: f32) {
        super::say(self.world, self.body.id, identifier, args, delay, interval);
    }

    /// Queues a speech line about a hull (fills `[roomname]`).
    pub fn say_at(
        &mut self,
        identifier: &str,
        args: &[(&str, String)],
        hull: Option<Entity>,
        delay: f32,
        interval: f32,
    ) {
        super::say_at(
            self.world,
            self.body.id,
            identifier,
            args,
            hull,
            delay,
            interval,
        );
    }

    /// Path seek toward a host-frame point (m) with weight 1.
    pub fn seek_path(&mut self, target: abyssal_physics::Vec2, opts: &SeekOptions<'_>) {
        self.nav().seek(target, 1.0, opts);
    }

    /// The bot's entity.
    pub fn me(&self) -> Entity {
        self.body.e
    }

    /// The bot's game id.
    pub fn id(&self) -> EntityId {
        self.body.id
    }
}

/// The type of an objective and its own state.
#[derive(Debug, Clone)]
pub enum Kind {
    /// Placeholder while the type's code runs.
    Taken,
    /// Idle (§13).
    Idle(Box<Idle>),
    /// Find safety (§14).
    FindSafety(Box<FindSafety>),
    /// Go to, follow, wait (§15).
    GoTo(Box<GoTo>),
    /// A loop (§10).
    Loop(Box<LoopObj>),
    /// Fix one leak.
    FixLeak(Box<FixLeak>),
    /// Extinguish the fires of one hull.
    ExtinguishFire(Box<ExtinguishFire>),
    /// Repair one item.
    RepairItem(Box<RepairItem>),
    /// Operate an item.
    Operate(Box<Operate>),
    /// Get an item.
    GetItem(Box<GetItem>),
    /// Combat.
    Combat(Box<Combat>),
    /// Find diving gear (`ai-objectives.md` §12).
    FindDivingGear(Box<FindDivingGear>),
    /// Move an item into a container (`ai-objectives.md` §13).
    MoveItem(Box<MoveItem>),
    /// An order whose systems do not exist yet: it says "cannot do".
    Unsupported,
}

/// A type tag for "same type" rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tag {
    /// Idle.
    Idle,
    /// Find safety.
    FindSafety,
    /// Go to.
    GoTo,
    /// A loop (tag of the loop kind).
    Loop(super::objectives::loops::LoopTag),
    /// Fix leak.
    FixLeak,
    /// Extinguish fire.
    ExtinguishFire,
    /// Repair item.
    RepairItem,
    /// Operate.
    Operate,
    /// Get item.
    GetItem,
    /// Combat.
    Combat,
    /// Find diving gear.
    FindDivingGear,
    /// Move item.
    MoveItem,
    /// Unsupported.
    Unsupported,
}

/// An objective node.
#[derive(Debug, Clone)]
pub struct Objective {
    /// Unique id within the bot.
    pub uid: u64,
    /// Identifier (order identifier for order objectives).
    pub identifier: String,
    /// Option.
    pub option: String,
    /// Priority modifier.
    pub modifier: f32,
    /// Base priority (default rule).
    pub base_priority: f32,
    /// Last computed priority.
    pub priority: f32,
    /// Cumulated devotion.
    pub devotion: f32,
    /// Abandoned.
    pub abandon: bool,
    /// Completed.
    pub completed: bool,
    /// Checked since the last reset.
    pub checked: bool,
    /// An order objective (in the current-orders list).
    pub is_order: bool,
    /// The order priority (set by the manager for orders).
    pub order_priority: f32,
    /// One-shot boost for orders.
    pub force_highest: bool,
    /// Temporary force walk (cleared at each priority calculation).
    pub force_walk: bool,
    /// Subobjectives.
    pub subs: Vec<Objective>,
    /// The type.
    pub kind: Kind,
}

impl Objective {
    /// A new objective.
    pub fn new(uid: u64, identifier: &str, kind: Kind) -> Self {
        Self {
            uid,
            identifier: identifier.to_owned(),
            option: String::new(),
            modifier: 1.0,
            base_priority: 0.0,
            priority: 0.0,
            devotion: 0.0,
            abandon: false,
            completed: false,
            checked: false,
            is_order: false,
            order_priority: 0.0,
            force_highest: false,
            force_walk: false,
            subs: Vec::new(),
            kind,
        }
    }

    /// The type tag.
    pub fn tag(&self) -> Tag {
        match &self.kind {
            Kind::Taken | Kind::Unsupported => Tag::Unsupported,
            Kind::Idle(_) => Tag::Idle,
            Kind::FindSafety(_) => Tag::FindSafety,
            Kind::GoTo(_) => Tag::GoTo,
            Kind::Loop(l) => Tag::Loop(l.tag()),
            Kind::FixLeak(_) => Tag::FixLeak,
            Kind::ExtinguishFire(_) => Tag::ExtinguishFire,
            Kind::RepairItem(_) => Tag::RepairItem,
            Kind::Operate(_) => Tag::Operate,
            Kind::GetItem(_) => Tag::GetItem,
            Kind::Combat(_) => Tag::Combat,
            Kind::FindDivingGear(_) => Tag::FindDivingGear,
            Kind::MoveItem(_) => Tag::MoveItem,
        }
    }

    /// Concurrent: acts every tick together with its subobjectives.
    pub fn concurrent(&self) -> bool {
        matches!(
            self.kind,
            Kind::FindSafety(_) | Kind::Combat(_) | Kind::ExtinguishFire(_)
        )
    }

    /// Multiple instances allowed.
    pub fn multiple(&self) -> bool {
        matches!(
            self.kind,
            Kind::Operate(_) | Kind::GetItem(_) | Kind::FixLeak(_) | Kind::RepairItem(_)
        ) || matches!(&self.kind, Kind::Loop(l) if l.tag() == super::objectives::loops::LoopTag::Repair)
            || matches!(self.kind, Kind::ExtinguishFire(_))
    }

    /// Abandons when a subobjective fails.
    pub fn abandon_on_failed_subs(&self) -> bool {
        !matches!(
            self.kind,
            Kind::Loop(_)
                | Kind::GetItem(_)
                | Kind::GoTo(_)
                | Kind::Combat(_)
                | Kind::FindSafety(_)
                | Kind::FindDivingGear(_)
        )
    }

    /// Forces running (§3 step 17).
    pub fn force_run(&self) -> bool {
        match &self.kind {
            Kind::FindSafety(_)
            | Kind::FixLeak(_)
            | Kind::ExtinguishFire(_)
            | Kind::FindDivingGear(_) => true,
            Kind::Loop(l) => l.force_run(),
            _ => false,
        }
    }

    /// Keeps diving gear on (§9.1, `ai-human.md` §7.4; per type in
    /// `ai-objectives.md`).
    pub fn keeps_gear(&self, cx: &Cx<'_>) -> bool {
        use super::objectives::loops::LoopTag;
        match &self.kind {
            Kind::FindSafety(_)
            | Kind::FindDivingGear(_)
            | Kind::FixLeak(_)
            | Kind::ExtinguishFire(_)
            | Kind::Combat(_) => true,
            Kind::Loop(l) => matches!(l.tag(), LoopTag::FixLeaks | LoopTag::PumpWater),
            Kind::RepairItem(r) => super::objectives::item_hull(cx.world, r.item).is_none(),
            Kind::GoTo(g) => g.keeps_gear(cx),
            _ => false,
        }
    }

    /// Ignores unsafe hulls (§9.1).
    pub fn ignores_unsafe(&self) -> bool {
        matches!(self.kind, Kind::FindSafety(_) | Kind::Combat(_))
            || matches!(&self.kind, Kind::Loop(l) if l.tag() == super::objectives::loops::LoopTag::FightIntruders)
    }

    /// Allowed outside a submarine.
    pub fn allowed_outside(&self) -> bool {
        match &self.kind {
            Kind::FindSafety(_) | Kind::Combat(_) => true,
            Kind::GoTo(g) => g.allow_outside,
            _ => false,
        }
    }

    /// Can be completed (not abandoned; loops always).
    pub fn can_complete(&self) -> bool {
        match &self.kind {
            Kind::Loop(_) | Kind::FindSafety(_) => true,
            _ => !self.abandon,
        }
    }

    /// Has a subobjective with this uid.
    pub fn has_sub(&self, uid: u64) -> bool {
        self.subs.iter().any(|s| s.uid == uid)
    }

    /// Adds a subobjective (front or back), removing others of the same
    /// type unless multiple instances are allowed (§9.6).
    pub fn add_sub(&mut self, sub: Objective, front: bool) -> u64 {
        let uid = sub.uid;
        if !sub.multiple() {
            let tag = sub.tag();
            self.subs.retain(|s| s.tag() != tag);
        }
        if front {
            self.subs.insert(0, sub);
        } else {
            self.subs.push(sub);
        }
        uid
    }

    /// Removes a subobjective.
    pub fn remove_sub(&mut self, uid: Option<u64>) {
        if let Some(uid) = uid {
            self.subs.retain(|s| s.uid != uid);
        }
    }

    /// The "try add" pattern (§9.6): a remembered child that left the list
    /// is forgotten (nothing added this call); without one, `make` builds a
    /// new child. Returns true when a child exists now.
    pub fn try_add(
        &mut self,
        remembered: &mut Option<u64>,
        make: impl FnOnce() -> Option<Objective>,
    ) -> bool {
        if let Some(uid) = *remembered {
            if self.has_sub(uid) {
                return true;
            }
            *remembered = None;
            return false;
        }
        let Some(sub) = make() else {
            return false;
        };
        *remembered = Some(self.add_sub(sub, false));
        true
    }

    /// Reset (§9.5).
    pub fn reset(&mut self) {
        self.subs.clear();
        self.completed = false;
        self.checked = false;
        self.abandon = false;
        self.devotion = 0.0;
        take_kind(self, |k, _| k.reset());
    }

    /// The active objective (first subobjective down to a leaf).
    pub fn active(&self) -> &Objective {
        match self.subs.first() {
            Some(s) => s.active(),
            None => self,
        }
    }

    /// Pre-order walk of the tree.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Objective>) {
        out.push(self);
        for s in &self.subs {
            s.walk(out);
        }
    }

    /// Any objective in the active chain (the current objective and its
    /// first subobjectives) matching the predicate.
    pub fn any_active(&self, f: &dyn Fn(&Objective) -> bool) -> bool {
        f(self) || self.subs.first().is_some_and(|s| s.any_active(f))
    }

    /// The max of its own priority and its subobjectives'.
    pub fn current_priority(&self) -> f32 {
        self.subs
            .iter()
            .map(Objective::current_priority)
            .fold(self.priority, f32::max)
    }
}

/// Runs `f` with the kind taken out of the node.
pub fn take_kind<R>(o: &mut Objective, f: impl FnOnce(&mut Kind, &mut Objective) -> R) -> R {
    let mut k = std::mem::replace(&mut o.kind, Kind::Taken);
    let r = f(&mut k, o);
    o.kind = k;
    r
}

impl Kind {
    fn reset(&mut self) {
        match self {
            Kind::Idle(s) => s.reset(),
            Kind::FindSafety(s) => s.reset(),
            Kind::GoTo(s) => s.reset(),
            Kind::Loop(s) => s.reset(),
            Kind::FixLeak(s) => s.reset(),
            Kind::ExtinguishFire(s) => s.reset(),
            Kind::RepairItem(s) => s.reset(),
            Kind::Operate(s) => s.reset(),
            Kind::GetItem(s) => s.reset(),
            Kind::Combat(s) => s.reset(),
            Kind::FindDivingGear(s) => s.reset(),
            Kind::MoveItem(s) => s.reset(),
            Kind::Taken | Kind::Unsupported => {}
        }
    }
}

/// Is the objective allowed here (§9.2, the parts with data: hands and
/// the submarine context; outposts do not exist yet)?
pub fn allowed(o: &Objective, cx: &Cx<'_>) -> bool {
    if matches!(o.kind, Kind::Unsupported) {
        return false;
    }
    let one_hand = !matches!(o.kind, Kind::Idle(_) | Kind::FindSafety(_) | Kind::GoTo(_));
    if one_hand && cx.body.hands_disabled {
        return false;
    }
    if cx.body.sub.is_none() {
        return o.allowed_outside();
    }
    true
}

/// The raw priority rule of the type (§9.3).
pub fn raw_priority(o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
    if !allowed(o, cx) {
        if !matches!(o.kind, Kind::Loop(_)) && !o.is_order {
            o.abandon = true;
        }
        return 0.0;
    }
    take_kind(o, |k, o| match k {
        Kind::Idle(_) => 1.0,
        Kind::FindSafety(s) => s.priority(o, cx),
        Kind::GoTo(s) => s.priority(o, cx),
        Kind::Loop(s) => s.priority(o, cx),
        Kind::FixLeak(s) => s.priority(o, cx),
        Kind::ExtinguishFire(s) => s.priority(o, cx),
        Kind::RepairItem(s) => s.priority(o, cx),
        Kind::Operate(s) => s.priority(o, cx),
        Kind::GetItem(_) | Kind::FindDivingGear(_) | Kind::MoveItem(_) => default_priority(o),
        Kind::Combat(s) => s.priority(o, cx),
        Kind::Taken | Kind::Unsupported => 0.0,
    })
}

/// The default rule: order priority for orders, else base + devotion.
pub fn default_priority(o: &Objective) -> f32 {
    if o.is_order {
        o.order_priority
    } else {
        o.base_priority + o.devotion
    }
}

/// The recalculation at sorts (§9.3): clear temporary force-walk, compute,
/// clear force-highest.
pub fn recalculate(o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
    o.force_walk = false;
    let p = raw_priority(o, cx);
    o.priority = p;
    o.force_highest = false;
    p
}

/// Per-tick update (devotion, loops' timers), also when not current.
/// `first_of_current` = the objective is current or the first child of
/// the current one; `waiting` = the manager's wait timer runs.
pub fn update(o: &mut Objective, cx: &mut Cx<'_>, current: bool, waiting: bool) {
    if !o.is_order && !waiting && current && !matches!(o.kind, Kind::Idle(_)) {
        o.devotion = (o.devotion + DEVOTION_RATE * cx.dt).min(MAX_DEVOTION);
    }
    if matches!(o.kind, Kind::Idle(_)) {
        return;
    }
    let first = o.subs.first().map(|s| s.uid);
    for s in &mut o.subs {
        update(s, cx, current && Some(s.uid) == first, waiting);
    }
    take_kind(o, |k, o| match k {
        Kind::Loop(s) => s.update(o, cx),
        Kind::FindSafety(s) => s.update(o, cx, waiting),
        _ => {}
    });
}

/// The state check (§9.4 step 2); returns completed.
pub fn check_state(o: &mut Objective, cx: &mut Cx<'_>) -> bool {
    o.checked = true;
    let mut i = 0;
    while i < o.subs.len() {
        check_state(&mut o.subs[i], cx);
        let done = o.subs[i].completed;
        let failed = !o.subs[i].can_complete();
        if done || failed {
            let child = o.subs.remove(i);
            let handled = take_kind(o, |k, o| on_child_done(k, o, cx, &child, done));
            if !done && !handled && o.abandon_on_failed_subs() {
                if o.is_order {
                    o.reset();
                    return false;
                }
                o.abandon = true;
            }
            continue;
        }
        i += 1;
    }
    if o.subs.is_empty() || o.concurrent() {
        let done = take_kind(o, |k, o| completed(k, o, cx));
        if done {
            o.completed = true;
            take_kind(o, |k, o| on_completed(k, o, cx));
        }
    }
    o.completed
}

/// Tries to complete (§9.4).
pub fn try_complete(o: &mut Objective, cx: &mut Cx<'_>) {
    if o.completed {
        return;
    }
    if check_state(o, cx) || o.abandon {
        return;
    }
    if o.concurrent() {
        let uids: Vec<u64> = o.subs.iter().map(|s| s.uid).collect();
        for uid in uids {
            if let Some(s) = o.subs.iter_mut().find(|s| s.uid == uid) {
                try_complete(s, cx);
            }
        }
    } else if let Some(first) = o.subs.first_mut() {
        try_complete(first, cx);
    }
    if o.subs.is_empty() || o.concurrent() {
        take_kind(o, |k, o| act(k, o, cx));
    }
}

fn act(k: &mut Kind, o: &mut Objective, cx: &mut Cx<'_>) {
    match k {
        Kind::Idle(s) => s.act(o, cx),
        Kind::FindSafety(s) => s.act(o, cx),
        Kind::GoTo(s) => s.act(o, cx),
        Kind::Loop(_) => {}
        Kind::FixLeak(s) => s.act(o, cx),
        Kind::ExtinguishFire(s) => s.act(o, cx),
        Kind::RepairItem(s) => s.act(o, cx),
        Kind::Operate(s) => s.act(o, cx),
        Kind::GetItem(s) => s.act(o, cx),
        Kind::Combat(s) => s.act(o, cx),
        Kind::FindDivingGear(s) => s.act(o, cx),
        Kind::MoveItem(s) => s.act(o, cx),
        Kind::Taken => {}
        Kind::Unsupported => o.abandon = true,
    }
}

fn completed(k: &mut Kind, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
    match k {
        Kind::GoTo(s) => s.completed(o, cx),
        Kind::FixLeak(s) => s.completed(cx),
        Kind::ExtinguishFire(s) => s.completed(cx),
        Kind::RepairItem(s) => s.completed(cx),
        Kind::Operate(s) => s.done,
        Kind::GetItem(s) => s.completed(cx),
        Kind::Combat(s) => s.completed(cx),
        Kind::FindDivingGear(s) => s.completed(cx),
        Kind::MoveItem(s) => s.completed(cx),
        _ => false,
    }
}

fn on_completed(k: &mut Kind, o: &mut Objective, cx: &mut Cx<'_>) {
    if let Kind::GoTo(s) = k {
        s.on_completed(o, cx);
    }
}

fn on_child_done(
    k: &mut Kind,
    o: &mut Objective,
    cx: &mut Cx<'_>,
    child: &Objective,
    done: bool,
) -> bool {
    // A stowing move added by unequipping (`ai-human.md` §7.4) under any
    // objective: completion re-equips; abandonment re-equips and ignores
    // the container.
    if let Kind::MoveItem(m) = &child.kind
        && super::unequip::is_stow(cx, child.uid)
    {
        super::unequip::stow_done(cx, child.uid, m, done);
        return true;
    }
    match k {
        Kind::Loop(s) => s.on_child_done(o, cx, child, done),
        Kind::GoTo(s) => s.on_child_done(o, cx, child, done),
        Kind::FindDivingGear(s) => s.on_child_done(o, cx, child, done),
        Kind::MoveItem(s) => s.on_child_done(o, cx, child, done),
        Kind::FixLeak(s) => s.on_child_done(o, cx, child, done),
        Kind::ExtinguishFire(s) => s.on_child_done(o, cx, child, done),
        Kind::RepairItem(s) => s.on_child_done(o, cx, child, done),
        Kind::Operate(s) => s.on_child_done(o, cx, child, done),
        Kind::GetItem(s) => s.on_child_done(o, cx, child, done),
        Kind::Combat(s) => s.on_child_done(o, cx, child, done),
        Kind::FindSafety(s) => s.on_child_done(o, cx, child, done),
        _ => false,
    }
}

/// Sorts subobjectives (§9.6) of types that allow it (loops).
pub fn sort_subs(o: &mut Objective, cx: &mut Cx<'_>) {
    if !matches!(o.kind, Kind::Loop(_)) || o.subs.is_empty() {
        return;
    }
    let first = o.subs.first().map(|s| s.uid);
    for s in &mut o.subs {
        s.priority = raw_priority(s, cx);
    }
    super::manager::runtime_sort(&mut o.subs, |s| s.priority);
    let new_first = o.subs.first().map(|s| s.uid);
    if new_first != first {
        if let Some(f) = o.subs.first_mut() {
            f.reset();
        }
        if let Some(old) = first.and_then(|u| o.subs.iter_mut().find(|s| s.uid == u)) {
            old.devotion = 0.0;
        }
    }
}
