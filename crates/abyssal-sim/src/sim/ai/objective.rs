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
use super::objectives::loops::{LoopKind, LoopTag};
use super::objectives::{
    carry::MoveItem,
    combat::Combat,
    diving::FindDivingGear,
    escape::Escape,
    gardening::Tend,
    get_item::GetItem,
    go_back::GoBack,
    goto::GoTo,
    idle::Idle,
    loading::LoadItem,
    loops::LoopObj,
    operate::Operate,
    prepare::{GetItems, Prepare},
    ranching::Ranch,
    rescue::Rescue,
    safety::FindSafety,
    scrapping::ScrapItem,
    stowing::StowItem,
    tasks::ExtinguishFire,
    tasks::FixLeak,
    tasks::RepairItem,
    trip::Trip,
    watch::{InspectNoises, Search},
};
use super::pathfinder::Graph;
use super::summary::Summary;
use crate::EntityId;

// Matches original behaviour: devotion (ai-human.md §9.3, §11.2).
const DEVOTION_RATE: f32 = 5.0;
const MAX_DEVOTION: f32 = 10.0;
/// How long a forced highest priority lasts (s).
const FORCE_TIME: f32 = 1.0;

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
    /// The current order's go-to (follow, wait).
    pub goto: Option<Box<GoTo>>,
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

    /// Queues a speech line with its own cool-down key or fallback text.
    pub fn say_line(&mut self, line: &super::Line<'_>) {
        super::say_line(self.world, self.body.id, line, None);
    }

    /// The bot belongs to one of the player teams.
    pub fn on_player_team(&self) -> bool {
        use abyssal_content::jobs::Team;
        matches!(
            crate::sim::info::team_of(self.world, self.body.e),
            Team::Team1 | Team::Team2
        )
    }

    /// The bot speaks of its work: the crew, and the people of an outpost
    /// the player owns.
    pub fn speaks(&self) -> bool {
        use abyssal_content::jobs::Team;
        self.on_player_team()
            || (crate::sim::info::team_of(self.world, self.body.e) == Team::FriendlyNpc
                && crate::sim::npcs::team1_outpost_level(self.world))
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

    /// Obstacle avoidance of a swimmer (`ai-pathfinding.md` §6.4).
    pub fn avoid(&mut self, look_ahead: f32, weight: f32) {
        super::rays::avoid(
            self.world,
            &self.body,
            &mut self.brain.steering,
            look_ahead,
            weight,
        );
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
    /// Escape from handcuffs (`ai-objectives.md` §16).
    Escape(Box<Escape>),
    /// Return to the own submarine.
    Return(Box<GoBack>),
    /// Treat one character (`ai-objectives.md` §8.2).
    Rescue(Box<Rescue>),
    /// Put a loose item where it belongs (§17.3).
    Stow(Box<StowItem>),
    /// Bring an item to a machine (§17.4).
    Load(Box<LoadItem>),
    /// Take an item apart (§17.5).
    Scrap(Box<ScrapItem>),
    /// Tend the plants of one planter (§17.8).
    Tend(Box<Tend>),
    /// Looking after a pen of animals (Home & Harbor).
    Ranch(Box<Ranch>),
    /// Get ready with the items of an order (§14).
    Prepare(Box<Prepare>),
    /// Get several items (§11.4).
    GetItems(Box<GetItems>),
    /// Look where an enemy was heard (§15).
    Noises(Box<InspectNoises>),
    /// Search a character for stolen items (§17.6).
    Search(Box<Search>),
    /// A swim round the neighbourhood (§17.7).
    Trip(Box<Trip>),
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
    Loop(LoopTag),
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
    /// Escape from handcuffs.
    Escape,
    /// Return.
    Return,
    /// Treat a character.
    Rescue,
    /// Put an item away.
    Stow,
    /// Load an item.
    Load,
    /// Take an item apart.
    Scrap,
    /// Tend a planter.
    Tend,
    /// Look after a pen.
    Ranch,
    /// Get ready.
    Prepare,
    /// Get several items.
    GetItems,
    /// Inspect noises.
    Noises,
    /// Search a character.
    Search,
    /// A trip outside.
    Trip,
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
    /// An order that is over once this objective completes.
    pub dismiss_when_done: bool,
    /// The order priority (set by the manager for orders).
    pub order_priority: f32,
    /// One-shot boost for orders.
    pub force_highest: bool,
    /// How long the boost stays without a new one (s).
    force_left: f32,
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
            dismiss_when_done: false,
            order_priority: 0.0,
            force_highest: false,
            force_left: 0.0,
            force_walk: false,
            subs: Vec::new(),
            kind,
        }
    }

    /// Asks for the highest order priority at the next sort; lasts a second.
    pub fn force(&mut self) {
        if !self.force_highest {
            self.force_highest = true;
            self.force_left = FORCE_TIME;
        }
    }

    /// The order priority query (§11.9): `busy` = the type goes first while
    /// it has subobjectives.
    pub fn rank(&self, busy: bool) -> f32 {
        if self.force_highest || (busy && !self.subs.is_empty()) {
            super::manager::HIGHEST_ORDER
        } else {
            self.order_priority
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
            Kind::Escape(_) => Tag::Escape,
            Kind::Return(_) => Tag::Return,
            Kind::Rescue(_) => Tag::Rescue,
            Kind::Stow(_) => Tag::Stow,
            Kind::Load(_) => Tag::Load,
            Kind::Scrap(_) => Tag::Scrap,
            Kind::Tend(_) => Tag::Tend,
            Kind::Ranch(_) => Tag::Ranch,
            Kind::Prepare(_) => Tag::Prepare,
            Kind::GetItems(_) => Tag::GetItems,
            Kind::Noises(_) => Tag::Noises,
            Kind::Search(_) => Tag::Search,
            Kind::Trip(_) => Tag::Trip,
        }
    }

    /// Concurrent: acts every tick together with its subobjectives.
    pub fn concurrent(&self) -> bool {
        matches!(
            self.kind,
            Kind::FindSafety(_) | Kind::Combat(_) | Kind::ExtinguishFire(_) | Kind::Stow(_)
        )
    }

    /// Multiple instances allowed.
    pub fn multiple(&self) -> bool {
        matches!(
            self.kind,
            Kind::Operate(_)
                | Kind::GetItem(_)
                | Kind::GetItems(_)
                | Kind::FixLeak(_)
                | Kind::RepairItem(_)
                | Kind::Stow(_)
        ) || matches!(&self.kind, Kind::Loop(l) if l.tag() == LoopTag::Repair)
            || matches!(self.kind, Kind::ExtinguishFire(_))
    }

    /// Abandons when a subobjective fails.
    pub fn abandon_on_failed_subs(&self) -> bool {
        !matches!(&self.kind, Kind::Operate(p) if p.workplace.is_some())
            && !matches!(
                self.kind,
                Kind::Loop(_)
                    | Kind::GetItem(_)
                    | Kind::GoTo(_)
                    | Kind::Combat(_)
                    | Kind::FindSafety(_)
                    | Kind::FindDivingGear(_)
                    | Kind::Trip(_)
                    | Kind::Idle(_)
            )
    }

    /// Forces running (§3 step 17).
    pub fn force_run(&self) -> bool {
        match &self.kind {
            Kind::FindSafety(_)
            | Kind::FixLeak(_)
            | Kind::ExtinguishFire(_)
            | Kind::Rescue(_)
            | Kind::FindDivingGear(_) => true,
            Kind::Loop(l) => l.force_run(),
            _ => false,
        }
    }

    /// Keeps diving gear on (§9.1, `ai-human.md` §7.4; per type in
    /// `ai-objectives.md`).
    pub fn keeps_gear(&self, cx: &Cx<'_>) -> bool {
        match &self.kind {
            Kind::FindSafety(_)
            | Kind::FindDivingGear(_)
            | Kind::FixLeak(_)
            | Kind::ExtinguishFire(_)
            | Kind::Rescue(_)
            | Kind::Stow(_)
            | Kind::Prepare(_)
            | Kind::GetItems(_)
            | Kind::Combat(_) => true,
            Kind::Trip(t) => t.outside(),
            Kind::Loop(l) => matches!(
                l.tag(),
                LoopTag::FixLeaks | LoopTag::PumpWater | LoopTag::Rescue | LoopTag::Cleanup
            ),
            Kind::RepairItem(r) => super::objectives::item_hull(cx.world, r.item).is_none(),
            Kind::GoTo(g) => g.keeps_gear(cx),
            _ => false,
        }
    }

    /// Ignores unsafe hulls (§9.1).
    pub fn ignores_unsafe(&self) -> bool {
        matches!(self.kind, Kind::FindSafety(_) | Kind::Combat(_))
            || matches!(&self.kind, Kind::Loop(l) if matches!(
                l.tag(),
                LoopTag::FightIntruders | LoopTag::FindThieves
            ))
    }

    /// Takes held items away when they are not needed (§9.1).
    pub fn tidies_hands(&self) -> bool {
        match &self.kind {
            Kind::Idle(_) | Kind::Operate(_) | Kind::Escape(_) => true,
            Kind::Loop(l) => matches!(l.tag(), LoopTag::PumpWater | LoopTag::ChargeBatteries),
            _ => false,
        }
    }

    /// Hands it needs (§9.1).
    fn hands(&self) -> Hands {
        match &self.kind {
            Kind::ExtinguishFire(_)
            | Kind::FixLeak(_)
            | Kind::Stow(_)
            | Kind::Search(_)
            | Kind::Rescue(_) => Hands::Both,
            Kind::Loop(l) => match l.tag() {
                LoopTag::Extinguish
                | LoopTag::FixLeaks
                | LoopTag::Load
                | LoopTag::Deconstruct
                | LoopTag::Gardening
                | LoopTag::FindThieves => Hands::Both,
                LoopTag::Repair | LoopTag::PumpWater | LoopTag::ChargeBatteries => Hands::One,
                LoopTag::Rescue | LoopTag::Cleanup | LoopTag::FightIntruders => Hands::Any,
            },
            Kind::GetItem(_)
            | Kind::GetItems(_)
            | Kind::MoveItem(_)
            | Kind::FindDivingGear(_)
            | Kind::Load(_)
            | Kind::Scrap(_)
            | Kind::Tend(_)
            | Kind::Ranch(_)
            | Kind::Operate(_)
            | Kind::Prepare(_)
            | Kind::RepairItem(_) => Hands::One,
            _ => Hands::Any,
        }
    }

    /// Submarines it is done in (§9.1).
    fn places(&self) -> Places {
        match &self.kind {
            Kind::Idle(_)
            | Kind::FindSafety(_)
            | Kind::GoTo(_)
            | Kind::Combat(_)
            | Kind::Escape(_)
            | Kind::Return(_)
            | Kind::Operate(_)
            | Kind::Rescue(_)
            | Kind::ExtinguishFire(_)
            | Kind::FixLeak(_)
            | Kind::Trip(_) => Places::Any,
            Kind::Loop(l) if matches!(l.kind, LoopKind::FightIntruders { anywhere: true }) => {
                Places::Any
            }
            Kind::Loop(l) => match l.tag() {
                LoopTag::Extinguish | LoopTag::Rescue => Places::Any,
                LoopTag::FixLeaks | LoopTag::Repair | LoopTag::Deconstruct => Places::Friendly,
                _ => Places::Own,
            },
            Kind::RepairItem(_) | Kind::Scrap(_) | Kind::Tend(_) | Kind::Ranch(_) => {
                Places::Friendly
            }
            _ => Places::Own,
        }
    }

    /// Allowed outside a submarine.
    pub fn allowed_outside(&self) -> bool {
        match &self.kind {
            Kind::FindSafety(_)
            | Kind::Combat(_)
            | Kind::Return(_)
            | Kind::Escape(_)
            | Kind::Rescue(_)
            | Kind::Trip(_) => true,
            Kind::Loop(l) => l.tag() == LoopTag::Rescue,
            Kind::GoTo(g) => g.allow_outside,
            Kind::Operate(p) => p.workplace == Some(true),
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
            Kind::Escape(s) => s.reset(),
            Kind::Return(s) => s.reset(),
            Kind::Rescue(s) => s.reset(),
            Kind::Stow(s) => s.reset(),
            Kind::Load(s) => s.reset(),
            Kind::Scrap(s) => s.reset(),
            Kind::Tend(s) => s.reset(),
            Kind::Ranch(s) => s.reset(),
            Kind::Prepare(s) => s.reset(),
            Kind::GetItems(s) => s.reset(),
            Kind::Noises(s) => s.reset(),
            Kind::Search(s) => s.reset(),
            Kind::Trip(s) => s.reset(),
            Kind::Taken | Kind::Unsupported => {}
        }
    }
}

/// Hands an objective needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hands {
    Any,
    One,
    Both,
}

/// Submarines an objective is done in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Places {
    /// The own team's.
    Own,
    /// Those of friendly NPCs too.
    Friendly,
    Any,
}

/// Is the objective allowed here (§9.2)?
pub fn allowed(o: &Objective, cx: &Cx<'_>) -> bool {
    use abyssal_content::jobs::Team;
    if matches!(o.kind, Kind::Unsupported) {
        return false;
    }
    // Creatures that never had hands need none.
    let handless = cx
        .world
        .get::<crate::sim::characters::Ragdoll>(cx.me())
        .is_none_or(|r| {
            use abyssal_content::characters::LimbType::{LeftHand, RightHand};
            !r.limbs
                .iter()
                .any(|l| matches!(l.limb_type, LeftHand | RightHand))
        });
    let hands = match o.hands() {
        _ if handless => true,
        Hands::Any => true,
        Hands::One => !cx.body.hands_disabled,
        Hands::Both => {
            !super::objectives::combat::handcuffed(cx.world, cx.me())
                && super::arms::has_both_hands(cx.world, cx.me())
        }
    };
    if !hands {
        return false;
    }
    let Some(sub) = cx.body.sub else {
        return o.allowed_outside();
    };
    let places = o.places();
    if places == Places::Any || super::conduct::is_escorted(cx.world, cx.me()) {
        return true;
    }
    let team = super::conduct::sub_team(cx.world, sub);
    let mine = crate::sim::info::team_of(cx.world, cx.me());
    let kind = crate::sim::events::world::submarine_type(cx.world, sub).unwrap_or_default();
    let outpost =
        kind.eq_ignore_ascii_case("outpost") || kind.eq_ignore_ascii_case("outpostmodule");
    (places == Places::Friendly && team == Team::FriendlyNpc)
        // The people of an outpost the player owns.
        || (outpost && team == Team::Team1 && mine == Team::FriendlyNpc)
        || team == mine
        // A submarine nobody was given (test scenes).
        || (team == Team::None && matches!(kind, "" | "Player" | "player"))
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
        Kind::GetItem(_)
        | Kind::GetItems(_)
        | Kind::FindDivingGear(_)
        | Kind::MoveItem(_)
        | Kind::Scrap(_) => default_priority(o),
        Kind::Rescue(s) => s.priority(o, cx),
        Kind::Stow(s) => s.priority(o, cx),
        Kind::Load(s) => s.priority(o, cx),
        Kind::Tend(s) => s.priority(o, cx),
        Kind::Ranch(s) => s.priority(o),
        Kind::Prepare(s) => s.priority(o),
        Kind::Noises(s) => s.priority(o),
        Kind::Search(s) => s.priority(o, cx),
        Kind::Trip(_) => super::objectives::trip::PRIORITY,
        Kind::Combat(s) => s.priority(o, cx),
        Kind::Escape(s) => s.priority(cx),
        Kind::Return(s) => s.priority(o),
        Kind::Taken | Kind::Unsupported => 0.0,
    })
}

/// The default rule: order priority for orders, else base + devotion.
pub fn default_priority(o: &Objective) -> f32 {
    if o.is_order {
        o.rank(false)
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

/// The objective is no longer the current one.
pub fn deselect(o: &mut Objective, cx: &mut Cx<'_>) {
    o.devotion = 0.0;
    take_kind(o, |k, o| match k {
        Kind::Idle(_) => Idle::deselected(o, cx),
        Kind::Operate(s) => s.deselected(o, cx),
        Kind::Loop(l) => l.deselected(o, cx),
        Kind::Rescue(_) | Kind::Search(_) => {
            crate::sim::characters::drag::release(cx.world, cx.body.e);
        }
        _ => {}
    });
}

/// Per-tick update (devotion, loops' timers), also when not current.
/// `first_of_current` = the objective is current or the first child of
/// the current one; `waiting` = the manager's wait timer runs.
pub fn update(o: &mut Objective, cx: &mut Cx<'_>, current: bool, waiting: bool) {
    if o.force_left > 0.0 {
        o.force_left -= cx.dt;
    } else {
        o.force_highest = false;
    }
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
        Kind::Escape(s) => s.update(cx),
        Kind::Noises(s) => s.update(o, cx),
        Kind::Trip(s) => s.update(o, cx),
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
        Kind::Escape(s) => s.act(cx),
        Kind::Return(s) => s.act(o, cx),
        Kind::Rescue(s) => s.act(o, cx),
        Kind::Stow(s) => s.act(o, cx),
        Kind::Load(s) => s.act(o, cx),
        Kind::Scrap(s) => s.act(o, cx),
        Kind::Tend(s) => s.act(o, cx),
        Kind::Ranch(s) => s.act(o, cx),
        Kind::Prepare(s) => s.act(o, cx),
        Kind::GetItems(s) => s.act(o, cx),
        Kind::Search(s) => s.act(o, cx),
        Kind::Trip(s) => s.act(o, cx),
        Kind::Taken | Kind::Noises(_) => {}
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
        Kind::Return(s) => s.completed(cx),
        Kind::Rescue(s) => s.completed(cx),
        Kind::Stow(s) => s.completed(o, cx),
        Kind::Load(s) => s.done,
        Kind::Scrap(s) => s.completed(o, cx),
        Kind::Tend(s) => s.completed(),
        Kind::Ranch(s) => s.completed(),
        Kind::Prepare(s) => s.done,
        Kind::GetItems(s) => s.completed(o),
        Kind::Search(s) => s.done,
        Kind::Trip(s) => s.done,
        _ => false,
    }
}

fn on_completed(k: &mut Kind, o: &mut Objective, cx: &mut Cx<'_>) {
    match k {
        Kind::GoTo(s) => s.on_completed(o, cx),
        Kind::Rescue(s) => s.on_completed(cx),
        _ => {}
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
        Kind::Idle(s) => s.on_child_done(child, done),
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
        Kind::Return(s) => s.on_child_done(cx, child, done),
        Kind::Rescue(s) => s.on_child_done(o, cx, child, done),
        Kind::Stow(s) => s.on_child_done(o, cx, child, done),
        Kind::Load(s) => s.on_child_done(o, cx, child, done),
        Kind::Scrap(s) => s.on_child_done(o, cx, child, done),
        Kind::Tend(s) => s.on_child_done(o, cx, child, done),
        Kind::Ranch(s) => s.on_child_done(o, cx, child, done),
        Kind::Prepare(s) => s.on_child_done(o, child, done),
        Kind::GetItems(s) => s.on_child_done(o, done),
        Kind::Noises(s) => s.on_child_done(child),
        Kind::Search(s) => s.on_child_done(o, cx, child, done),
        Kind::Trip(s) => s.on_child_done(cx, child, done),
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
