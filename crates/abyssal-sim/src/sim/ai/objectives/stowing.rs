// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tidying up: which items lie about, and putting one of them where it
//! belongs.
//!
//! Rules: docs/specs/ai-objectives.md §17.2 (cleanable items), §17.3
//! (cleanup item; the loop is in [`super::loops`]).

use bevy_ecs::prelude::{Entity, World};

use super::carry::MoveItem;
use super::distance_factor;
use crate::sim::ItemRef;
use crate::sim::ai::manager::LOWEST_ORDER;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::{conduct, items, unequip};
use crate::sim::crew::CrewState;
use crate::sim::effects::{Target, Value, props};
use crate::sim::inventory::{Inventories, InventoryDefs};
use crate::sim::items::RuntimePrefabs;
use abyssal_content::prefabs::inventory::slot;

// Matches original behaviour: `ai-objectives.md` §17.3.
const MAX_DISTANCE: f32 = 5000.0;
const NEAR: f32 = 0.9;
const CARRIED_BONUS: f32 = 90.0;

/// What a caller of [`cleanable`] allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Items in containers count.
    pub unload: bool,
    /// Only out of containers tagged `allowcleanup`.
    pub valid_container: bool,
    /// Items marked for deconstruction are left alone.
    pub skip_marked: bool,
}

impl Rules {
    /// The cleanup loop's.
    pub const CLEANUP: Self = Self {
        unload: true,
        valid_container: true,
        skip_marked: true,
    };
    /// Those of a bot with nothing to do.
    pub const IDLE: Self = Self {
        unload: false,
        ..Self::CLEANUP
    };
    /// Those of deconstructing.
    pub const SCRAP: Self = Self {
        unload: true,
        valid_container: false,
        skip_marked: false,
    };
}

/// The prefab can lie about: it is picked up by hand and has a place where
/// it belongs.
pub fn has_a_place(world: &World, item: Entity) -> bool {
    let Some(p) = world
        .get::<ItemRef>(item)
        .and_then(|r| world.get_resource::<RuntimePrefabs>()?.0.get(r.prefab))
    else {
        return false;
    };
    !p.supplies.preferred.is_empty() && !attached(world, item)
}

fn attached(world: &World, item: Entity) -> bool {
    world
        .get::<crate::sim::interaction::ItemInteract>(item)
        .is_some_and(|i| i.attached)
}

/// Somebody can pick the item up (doors aside).
pub fn can_be_picked(world: &World, item: Entity) -> bool {
    use abyssal_content::prefabs::interaction::ComponentRole;
    world
        .get::<crate::sim::interaction::ItemInteract>(item)
        .is_some_and(|i| {
            i.components
                .iter()
                .any(|c| c.can_be_picked && !matches!(c.role, ComponentRole::Door))
        })
}

/// The container the item lies in directly.
pub fn holder(world: &World, item: Entity) -> Option<Entity> {
    let id = items::id_of(world, item)?;
    let c = world.get_resource::<Inventories>()?.container_of(id)?;
    items::entity_of(world, c)
}

/// The item is marked for deconstruction.
pub fn marked(world: &World, item: Entity) -> bool {
    items::id_of(world, item).is_some_and(|i| {
        world
            .get_resource::<CrewState>()
            .is_some_and(|c| c.deconstruct.contains(&i))
    })
}

/// The item is in a room of a submarine whose items the bot may use and
/// that is connected to its own.
pub fn in_reachable_sub(world: &World, me: Entity, item: Entity) -> bool {
    let sub = conduct::sub_of(world, item);
    let mine = conduct::sub_of(world, me);
    super::item_hull(world, item).is_some()
        && sub.is_some_and(|s| conduct::may_use(world, me, s))
        && (mine.is_none() || conduct::subs_connected(world, mine, sub))
}

/// A container bots may empty while they clean up.
pub fn valid_container(world: &World, me: Entity, container: Entity) -> bool {
    items::has_tag(world, container, "allowcleanup")
        && items::accessible(world, me, container)
        && holder(world, container).is_none()
        && !items::contained(world, container).is_empty()
        && in_reachable_sub(world, me, container)
        && !crate::sim::ballast_flora::claimed_by_flora(world, container)
}

/// Any wire of the item's own ends or of its connection panel is connected.
fn wired(world: &World, item: Entity) -> bool {
    let Some((id, net)) =
        items::id_of(world, item).zip(world.get_resource::<crate::sim::power::PowerNet>())
    else {
        return false;
    };
    if world.get::<crate::sim::wiring::WireState>(item).is_some() {
        return net
            .wires()
            .iter()
            .any(|w| w.id == id && w.ends.iter().any(Option::is_some));
    }
    net.item_wired(id)
}

/// The bot can put the item into a general slot or its hands.
pub fn fits(world: &World, me: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (items::id_of(world, me), items::id_of(world, item)) else {
        return false;
    };
    if items::owns(world, me, item) {
        return true;
    }
    let (Some(store), Some(defs)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<InventoryDefs>(),
    ) else {
        return false;
    };
    let Some(def) = world
        .get::<ItemRef>(item)
        .and_then(|r| defs.0.get(r.prefab))
    else {
        return false;
    };
    let slots = def.allowed_slots();
    let hands = slot::RIGHT_HAND | slot::LEFT_HAND;
    let Some(f) = crate::sim::inventory::EcsFacts::new(world) else {
        return false;
    };
    let free = store.character_inventory(cid).is_some_and(|inv| {
        store.get(inv).is_some_and(|i| {
            (0..i.slots.len()).any(|k| {
                i.slot_type(k) == Some(slot::ANY)
                    && store.can_put_in_slot(&f, iid, inv, k, false, false)
            })
        })
    });
    (slots.contains(&slot::ANY) && free)
        || slots.iter().any(|s| {
            // The hands it needs hold nothing that cannot be let go.
            s & hands != 0
                && s & !hands == 0
                && items::held(world, me)
                    .iter()
                    .all(|&h| !items::has_tag(world, h, "handlocker"))
        })
}

/// An item somebody should put away (§17.2).
pub fn cleanable(world: &World, me: Entity, item: Entity, rules: Rules) -> bool {
    use abyssal_content::jobs::Team;
    if !can_be_picked(world, item) || attached(world, item) {
        return false;
    }
    let kept = matches!(
        props::read(world, Target::Item(item), "dontcleanup"),
        Some(Value::Bool(true))
    );
    let player = matches!(
        crate::sim::info::team_of(world, me),
        Team::Team1 | Team::Team2
    );
    if kept || (player && crate::sim::ai::theft::illegitimate(world, item)) {
        return false;
    }
    let root = items::root_of(world, item);
    if let Some(c) = holder(world, item) {
        if !rules.unload || (rules.valid_container && !valid_container(world, me, c)) {
            return false;
        }
    } else if root != item {
        return false;
    }
    if rules.skip_marked && marked(world, item) {
        return false;
    }
    if !player && root == item && !of_the_house(world, item) {
        return false;
    }
    let sub = conduct::sub_of(world, item);
    let flora = super::item_hull(world, item)
        .zip(sub)
        .is_some_and(|(h, s)| crate::sim::ballast_flora::hull_has_flora(world, h, s));
    !flora
        && items::accessible(world, me, item)
        && in_reachable_sub(world, me, item)
        && !wired(world, item)
        && !world
            .get::<crate::sim::ropes::Rope>(item)
            .is_some_and(|r| r.target.is_some() && !r.snapped)
        && fits(world, me, item)
}

/// The people of an outpost nobody of the players owns put away only what
/// belongs to it.
fn of_the_house(world: &World, item: Entity) -> bool {
    use abyssal_content::jobs::Team;
    let Some(s) = conduct::sub_of(world, item) else {
        return true;
    };
    let outpost = world
        .get_resource::<crate::sim::info::SubAccess>()
        .and_then(|a| a.0.get(s))
        .is_some_and(|i| i.outpost);
    !outpost
        || matches!(conduct::sub_team(world, s), Team::Team1 | Team::Team2)
        || world
            .get::<crate::sim::supplies::PlacedOrigin>(item)
            .is_some_and(|p| p.spawned_in_non_player)
}

/// Has the item put away when the bot finds the time (`ai-human.md` §7.7).
pub fn store(cx: &mut Cx<'_>, item: Entity) {
    let me = cx.me();
    if cx
        .body
        .sub
        .is_some_and(|s| conduct::may_use(cx.world, me, s))
    {
        let uid = cx.uid();
        let o = StowItem::objective(uid, item, true);
        cx.brain.follow_ups.push(o);
    }
}

/// Cleanup item (§17.3).
#[derive(Debug, Clone, PartialEq)]
pub struct StowItem {
    /// The item.
    pub item: Entity,
    /// The player pointed at it, or it is in the way.
    pub is_priority: bool,
    carry: Option<u64>,
    done: bool,
}

impl StowItem {
    /// An objective node.
    pub fn objective(uid: u64, item: Entity, is_priority: bool) -> Objective {
        let s = Self {
            item,
            is_priority,
            carry: None,
            done: false,
        };
        Objective::new(uid, "cleanup item", Kind::Stow(Box::new(s)))
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.carry = None;
    }

    /// Priority.
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let carried = items::owns(cx.world, cx.me(), self.item);
        let near = self.is_priority || super::item_hull(cx.world, self.item) == cx.body.hull;
        let f = match items::world_pos(cx.world, self.item) {
            Some(p) if !near => distance_factor(cx.body.world, p, 0.0, 5.0, MAX_DISTANCE, NEAR),
            _ => NEAR,
        };
        let less = match (self.is_priority, carried) {
            (true, _) => 1.0,
            (_, true) => 2.0,
            _ => 3.0,
        };
        let bonus = if carried { CARRIED_BONUS } else { 0.0 };
        let t = ((o.devotion + bonus) / 100.0 + f * o.modifier).clamp(0.0, 1.0);
        let p = (LOWEST_ORDER - less) * t;
        if self.carry.is_none() { p / 2.0 } else { p }
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        if !o.subs.is_empty() {
            return;
        }
        let Some(c) = unequip::find_container(cx, self.item) else {
            o.abandon = true;
            return;
        };
        let equip = held_when_carried(cx.world, self.item);
        let uid = cx.uid();
        let mut m = MoveItem::fetching(self.item, c, equip);
        m.whole_stack = true;
        m.reequip = equip;
        self.carry = Some(o.add_sub(m.objective(uid), false));
    }

    /// Completed, or given up because the item is none of its business any
    /// more.
    pub fn completed(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> bool {
        let (w, me) = (&*cx.world, cx.me());
        let gone = w.get::<crate::sim::GameId>(self.item).is_none();
        let root = items::root_of(w, self.item);
        let elsewhere = root != self.item && root != me && {
            !cx.orders.has("cleanupitems")
                || holder(w, self.item).is_some_and(|c| !valid_container(w, me, c))
        };
        if !self.done
            && (gone || elsewhere || items::ignored_by_ai(w, self.item) || marked(w, self.item))
        {
            o.abandon = true;
        }
        self.done && !o.abandon
    }

    /// The item has arrived, or not.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) != self.carry {
            return false;
        }
        self.carry = None;
        if held_when_carried(cx.world, self.item) {
            unequip::reequip(cx);
        }
        if done {
            self.done = true;
            o.completed = true;
        } else {
            o.abandon = true;
        }
        true
    }

    /// Lets go of the item.
    pub fn drop_target(&self, cx: &mut Cx<'_>) {
        if items::owns(cx.world, cx.me(), self.item) {
            items::drop_item(cx.world, cx.me(), self.item);
        }
    }
}

/// The item is carried in the hands: it is holdable, or fits neither a
/// general slot alone nor one it would be worn in.
fn held_when_carried(world: &World, item: Entity) -> bool {
    let worn = slot::CARD
        | slot::HEAD
        | slot::HEADSET
        | slot::INNER_CLOTHES
        | slot::OUTER_CLOTHES
        | slot::HEALTH_INTERFACE;
    if world
        .get::<crate::sim::weapons::Weapon>(item)
        .is_some_and(|w| !w.defs.defs.holdables.is_empty())
    {
        return true;
    }
    let slots = world
        .get::<ItemRef>(item)
        .and_then(|r| world.get_resource::<InventoryDefs>()?.0.get(r.prefab))
        .map(|d| d.allowed_slots())
        .unwrap_or_default();
    slots.iter().any(|&s| s != slot::ANY) && !slots.iter().any(|&s| s & worn != 0)
}
