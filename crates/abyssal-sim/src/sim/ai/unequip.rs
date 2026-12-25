// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Taking diving gear off and putting away what is in the hands when it is no
//! longer needed.
//!
//! Rules: docs/specs/ai-human.md §7.4, §7.5
//! (finding a container: the scores, the path check), docs/specs/ai-core.md
//! §3.9 (re-equipping what wearing the gear pushed out of its slots).
//!
//! Abyssal deviation (`AiTweaks::return_diving_gear`, on by default):
//! gear goes back to the container it was taken from, also when the bot is
//! busy; it is dropped only when no container is reachable.
//!
//! Step 3 (what else is in the hands) is [`tidy`].
//!
//! What is left elsewhere is [`crate::sim::relocation`] (§7.6).
//! Not implemented: shuttles and non-friendly subs among the
//! keep-on reasons (no submarine types or teams yet). The container search
//! runs in one call instead of incrementally.

use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::Entity;

use super::gear::{self, GearKind};
use super::items;
use super::manager::Manager;
use super::objective::{Cx, Kind, Objective};
use super::objectives::carry::MoveItem;
use super::objectives::to_host_m;
use super::pathfinder::Node;
use crate::sim::inventory::{
    EcsFacts, Facts as _, Inventories, PutOptions, with_world_inventories,
};
use crate::sim::supplies::SupplyLibrary;
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemRef, SubIndex};

// Matches original behaviour: §7.4 thresholds.
const KEEP_OXYGEN: f32 = 40.0;
const DROP_PRIORITY: f32 = 50.0;
const SUFFOCATING_TANK: f32 = 1.0;

/// What the walk over the current objective tree found (§7.4 step 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeVerdict {
    /// Nothing decisive.
    #[default]
    None,
    /// A go-to needs gear on its way: remove nothing.
    PathNeedsGear,
    /// A go-to mimics a followed character who has (or lacks) diving gear.
    Mimic {
        /// The followed character has diving gear.
        followed_has_gear: bool,
    },
}

/// The facts of §7.4 step 2.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Facts {
    /// Suffocating in a suit.
    pub suffocating: bool,
    /// The current hull needs gear (§7.1).
    pub hull_needs_gear: bool,
    /// Any keep-on reason holds.
    pub keep: bool,
    /// Player team with a current wait order.
    pub player_wait: bool,
    /// The hull has oxygen.
    pub hull_has_oxygen: bool,
    /// Find safety is current.
    pub find_safety_current: bool,
    /// Oxygen available (0…100).
    pub oxygen_available: f32,
    /// Idle is current.
    pub idle_current: bool,
    /// The tree walk.
    pub tree: TreeVerdict,
}

/// What to take off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decision {
    /// Remove the suit.
    pub suit: bool,
    /// Take the mask off.
    pub mask: bool,
}

/// §7.4 step 2 on plain facts; `None` = the hull needs gear (and the bot
/// is not suffocating in a suit): nothing changes.
pub fn decide(f: &Facts) -> Option<Decision> {
    if f.hull_needs_gear && !f.suffocating {
        return None;
    }
    let mut keep = f.keep;
    let mut suit = !keep && !f.player_wait;
    if f.suffocating && f.hull_has_oxygen && (!f.find_safety_current || f.oxygen_available < 1.0) {
        keep = false;
        suit = true;
    }
    let mut mask = !keep;
    if !keep && !f.suffocating {
        if f.idle_current {
            suit = true;
            mask = true;
        } else {
            match f.tree {
                TreeVerdict::None => {}
                TreeVerdict::PathNeedsGear => {
                    suit = false;
                    mask = false;
                }
                TreeVerdict::Mimic { followed_has_gear } => {
                    suit = !followed_has_gear;
                    mask = !followed_has_gear;
                }
            }
        }
    }
    Some(Decision { suit, mask })
}

/// Suffocating in a suit (§7.4): low on oxygen, head out of water, a suit
/// worn and no oxygen source of at least 1 % carried.
pub fn suffocating_in_suit(cx: &Cx<'_>) -> bool {
    cx.brain.gear.low_oxygen
        && !cx.body.head_in_water
        && cx.brain.gear.wears_suit
        && !gear::carries_tank(cx.world, cx.me(), SUFFOCATING_TANK)
}

/// The running stow move has this uid.
pub fn is_stow(cx: &Cx<'_>, uid: u64) -> bool {
    cx.brain.stow == Some(uid)
}

/// A stow move ended: re-equip; an abandoned one ignores its container.
pub fn stow_done(cx: &mut Cx<'_>, uid: u64, m: &MoveItem, done: bool) {
    if cx.brain.stow == Some(uid) {
        cx.brain.stow = None;
    }
    if !done && !cx.brain.ignored_items.contains(&m.container) {
        cx.brain.ignored_items.push(m.container);
    }
    reequip(cx);
}

/// Re-equips the items wearing gear pushed out of their slots
/// (`ai-core.md` §3.9).
pub fn reequip(cx: &mut Cx<'_>) {
    let me = cx.me();
    for item in std::mem::take(&mut cx.brain.unequipped) {
        if items::owns(cx.world, me, item) {
            super::objectives::get_item::wear(cx.world, me, item);
        }
    }
}

fn walk_tree(cx: &Cx<'_>, current: &Objective) -> TreeVerdict {
    let mut all = Vec::new();
    current.walk(&mut all);
    for o in all {
        let Kind::GoTo(g) = &o.kind else {
            continue;
        };
        if g.needs_gear_on_path(cx) {
            return TreeVerdict::PathNeedsGear;
        }
        if g.follow
            && let super::objectives::goto::GoToTarget::Entity(f) = g.target
            && cx
                .world
                .get::<crate::sim::characters::Character>(f)
                .is_some()
        {
            return TreeVerdict::Mimic {
                followed_has_gear: gear::worn_of(cx.world, f, GearKind::Suit).is_some()
                    || gear::worn_of(cx.world, f, GearKind::Mask).is_some(),
            };
        }
    }
    TreeVerdict::None
}

/// The carried move-item (a suit) and the active go-to needing gear
/// (§7.4 step 1): returns (carrying, abandon the active go-to).
fn carrying(cx: &Cx<'_>, current: &Objective) -> (bool, bool) {
    let mut all = Vec::new();
    current.walk(&mut all);
    let mut carrying = false;
    let mut moves_suit = false;
    for o in &all {
        match &o.kind {
            Kind::MoveItem(m) => {
                carrying = true;
                moves_suit |= items::matches(cx.world, m.item, gear::SUIT_TAG);
            }
            Kind::GetItem(g) if g.contain_into.is_some() => carrying = true,
            _ => {}
        }
    }
    let active = current.active();
    let abandon = moves_suit
        && matches!(&active.kind, Kind::GoTo(g) if g.needs_gear_on_path(cx))
        && cx.brain.stow.is_none_or(|u| all.iter().any(|o| o.uid == u));
    (carrying, abandon)
}

/// The item stays in the hands until somebody takes it out of them: what a
/// job or a human prefab equips.
#[derive(bevy_ecs::prelude::Component, Debug, Clone, Copy, Default)]
pub struct StaysEquipped;

/// §7.4 for the bot, in its react cycle.
pub(crate) fn run(m: &mut Manager, cx: &mut Cx<'_>) {
    gear_off(m, cx);
    tidy(m, cx);
}

/// §7.4 step 3: the held items go to a slot, the bag or a container.
fn tidy(m: &mut Manager, cx: &mut Cx<'_>) {
    let me = cx.me();
    let Some(current) = m.current_objective() else {
        return;
    };
    if cx.body.hull.is_none()
        || cx.body.hands_disabled
        || cx.brain.stow.is_some()
        || !current.tidies_hands()
        || !current.active().tidies_hands()
        || carrying(cx, current).0
        || !cx
            .body
            .sub
            .is_some_and(|s| super::conduct::may_use(cx.world, me, s))
    {
        return;
    }
    let operated = match &current.kind {
        Kind::Operate(op) => [Some(op.item), op.target],
        _ => [None, None],
    };
    for item in items::held(cx.world, me) {
        if operated.contains(&Some(item))
            || cx.world.get::<StaysEquipped>(item).is_some()
            || items::has_tag(cx.world, item, "handlocker")
            || !super::nav::interactable(cx.world, me, item)
            || to_slot(cx, item, slot::ANY)
            || to_slot(cx, item, slot::BAG)
            || items::has_tag(cx.world, item, "weapon")
        {
            continue;
        }
        match find_container(cx, item) {
            Some(c) => {
                if add_stow(m, cx, item, c) {
                    return;
                }
            }
            None => {
                items::drop_item(cx.world, me, item);
                crate::sim::relocation::mark(cx.world, me, item, false);
            }
        }
    }
}

/// §7.4 steps 1–2: the diving gear.
fn gear_off(m: &mut Manager, cx: &mut Cx<'_>) {
    let Some(hull) = cx.body.hull else {
        return;
    };
    if cx.body.hands_disabled || m.current_objective().is_none() {
        return;
    }
    if cx
        .brain
        .stow
        .is_some_and(|u| !m.current_objective().is_some_and(|c| has_uid(c, u)))
    {
        cx.brain.stow = None;
    }
    let suffocating = suffocating_in_suit(cx);
    // Step 1.
    let (is_carrying, abandon_goto) = match m.current_objective() {
        Some(c) => carrying(cx, c),
        None => (false, false),
    };
    if is_carrying {
        if abandon_goto && let Some(c) = m.current_mut() {
            active_mut(c).abandon = true;
        }
        if !suffocating {
            return;
        }
    }
    // Step 2.
    if cx.brain.stow.is_some() && !suffocating {
        return;
    }
    let Some(current) = m.current_objective() else {
        return;
    };
    let hs = cx.world.get::<HullState>(hull);
    let oxygen_pct = hs.map_or(0.0, |h| {
        if h.volume() > 0.0 {
            h.oxygen / h.volume() * 100.0
        } else {
            0.0
        }
    });
    let wet = hs.is_some_and(|h| h.is_wet_room);
    let find_safety_current = matches!(current.kind, Kind::FindSafety(_));
    let mut tree = Vec::new();
    current.walk(&mut tree);
    let tree_keeps = tree.iter().any(|o| o.keeps_gear(cx));
    let keep = find_safety_current
        || cx.body.in_water
        || cx.body.head_in_water
        || cx.body.climbing
        || tree_keeps
        || oxygen_pct < KEEP_OXYGEN
        || wet;
    let player_wait =
        crate::sim::pvp::plays(cx.world, crate::sim::info::team_of(cx.world, cx.me()))
            && cx.orders.current_order.as_deref() == Some("wait");
    let facts = Facts {
        suffocating,
        hull_needs_gear: gear::bot_need(cx, Some(hull)).gear,
        keep,
        player_wait,
        hull_has_oxygen: oxygen_pct > 0.0,
        find_safety_current,
        oxygen_available: cx.brain.gear.oxygen_available,
        idle_current: matches!(current.kind, Kind::Idle(_)),
        tree: walk_tree(cx, current),
    };
    let Some(d) = decide(&facts) else {
        return;
    };
    let priority = m.current_priority();
    let me = cx.me();
    let give_back = cx
        .world
        .get_resource::<super::objectives::safety::AiTweaks>()
        .is_some_and(|t| t.return_diving_gear);
    if d.suit
        && let Some(suit) = gear::worn_of(cx.world, me, GearKind::Suit)
        && !items::has_tag(cx.world, suit, gear::INDOORS_TAG)
        && super::nav::interactable(cx.world, me, suit)
    {
        // Abyssal: a busy bot takes it back too.
        if suffocating || (priority >= DROP_PRIORITY && !give_back) {
            items::drop_item(cx.world, me, suit);
            crate::sim::relocation::mark(cx.world, me, suit, true);
            reequip(cx);
        } else if stow(m, cx, suit, give_back) {
            return;
        }
    }
    if d.mask
        && let Some(mask) = gear::worn_of(cx.world, me, GearKind::Mask)
    {
        // Abyssal: back where it came from before the pocket.
        if give_back
            && !suffocating
            && priority < DROP_PRIORITY
            && let Some(c) = origin_container(cx, mask)
        {
            add_stow(m, cx, mask, c);
            return;
        }
        if to_free_slot(cx, mask) {
            return;
        }
        if suffocating || (priority >= DROP_PRIORITY && !give_back) {
            items::drop_item(cx.world, me, mask);
            crate::sim::relocation::mark(cx.world, me, mask, true);
            reequip(cx);
        } else {
            stow(m, cx, mask, give_back);
        }
    }
}

fn has_uid(o: &Objective, uid: u64) -> bool {
    o.uid == uid || o.subs.iter().any(|s| has_uid(s, uid))
}

fn active_mut(o: &mut Objective) -> &mut Objective {
    if o.subs.is_empty() {
        return o;
    }
    active_mut(&mut o.subs[0])
}

/// Puts a carried item into a free slot of one of the types `slots`.
pub(crate) fn to_slot(cx: &mut Cx<'_>, item: Entity, slots: u32) -> bool {
    let (Some(cid), Some(iid)) = (
        items::id_of(cx.world, cx.me()),
        items::id_of(cx.world, item),
    ) else {
        return false;
    };
    with_world_inventories(cx.world, |s: &mut Inventories, f| {
        let Some(inv) = s.character_inventory(cid) else {
            return false;
        };
        let allowed = f
            .def(iid)
            .is_some_and(|d| d.allowed_slots().contains(&slots));
        allowed
            && s.put_auto(
                f,
                iid,
                inv,
                Some(cid),
                Some(&[slots]),
                PutOptions::default(),
            )
    })
    .unwrap_or(false)
}

/// Puts a worn item into a free general slot.
fn to_free_slot(cx: &mut Cx<'_>, item: Entity) -> bool {
    to_slot(cx, item, slot::ANY)
}

/// Stows an item: a reachable container → a move-item subobjective at the
/// front of the current objective (returns true); none → drop it and
/// re-equip. With `give_back` (Abyssal) the container it was taken from comes first.
fn stow(m: &mut Manager, cx: &mut Cx<'_>, item: Entity, give_back: bool) -> bool {
    let container = if give_back {
        origin_container(cx, item).or_else(|| find_container(cx, item))
    } else {
        find_container(cx, item)
    };
    match container {
        Some(container) => {
            // Stowed in an outpost it is still far from the crew's ship.
            crate::sim::relocation::mark(cx.world, cx.me(), item, true);
            add_stow(m, cx, item, container)
        }
        None => {
            items::drop_item(cx.world, cx.me(), item);
            crate::sim::relocation::mark(cx.world, cx.me(), item, true);
            reequip(cx);
            false
        }
    }
}

/// Adds the move-item subobjective that puts `item` into `container` at the
/// front of the current objective.
fn add_stow(m: &mut Manager, cx: &mut Cx<'_>, item: Entity, container: Entity) -> bool {
    let uid = cx.uid();
    let mv = Objective::new(
        uid,
        "move item",
        Kind::MoveItem(Box::new(MoveItem::new(item, container, true))),
    );
    if let Some(c) = m.current_mut() {
        c.add_sub(mv, true);
        cx.brain.stow = Some(uid);
        return true;
    }
    false
}

/// Abyssal: the container the item was taken out of, when it still takes
/// the item and the bot can reach it (`ai-human.md` §7.4 "Abyssal
/// deviation").
fn origin_container(cx: &mut Cx<'_>, item: Entity) -> Option<Entity> {
    let c = cx
        .world
        .get_resource::<super::GearOrigins>()?
        .0
        .get(&item)
        .copied()?;
    if cx.brain.ignored_items.contains(&c) {
        return None;
    }
    let me = cx.me();
    let accepts = {
        let w = &*cx.world;
        let f = EcsFacts::new(w)?;
        let store = w.get_resource::<Inventories>()?;
        let (cid, iid) = (items::id_of(w, c)?, items::id_of(w, item)?);
        let inv = *store.owned_by(cid).first()?;
        super::nav::interactable(w, me, c) && store.container_find_slot(&f, iid, inv).is_some()
    };
    if !accepts {
        return None;
    }
    let p = items::world_pos(cx.world, c)?;
    let t = to_host_m(cx.world, p, cx.body.sub);
    let node = |n: &Node| n.hull.is_some();
    let opts = super::nav::SeekOptions {
        node: Some(&node),
        ..super::nav::SeekOptions::default()
    };
    (!cx.nav().find(t, &opts).unreachable).then_some(c)
}

/// The container score of §7.5.
pub fn container_score(
    accepts: bool,
    restricted: bool,
    belongs: bool,
    primary: bool,
    secondary: bool,
    has_preferences: bool,
    locker: bool,
) -> f32 {
    if !accepts {
        return 0.0;
    }
    if restricted {
        return if belongs { 10.0 } else { 0.0 };
    }
    if primary {
        5.0
    } else if secondary {
        2.0
    } else if !has_preferences {
        1.0
    } else if locker {
        0.5
    } else {
        0.0
    }
}

/// §7.5: the best-scoring reachable container of the item's submarine.
pub(crate) fn find_container(cx: &mut Cx<'_>, item: Entity) -> Option<Entity> {
    let me = cx.me();
    let sub = cx.body.sub?;
    let iid = items::id_of(cx.world, item)?;
    let mut scored: Vec<(f32, Entity)> = Vec::new();
    {
        let w = &*cx.world;
        let f = EcsFacts::new(w)?;
        let store = w.get_resource::<Inventories>()?;
        let lib = w.get_resource::<SupplyLibrary>();
        let preferred = w
            .get::<ItemRef>(item)
            .and_then(|r| lib?.prefabs.get(r.prefab))
            .map(|p| p.preferred.clone());
        for &c in &w.resource::<EntityOrder>().items {
            if c == item
                || w.get::<SubIndex>(c).map(|s| s.0) != Some(sub)
                || cx.brain.ignored_items.contains(&c)
            {
                continue;
            }
            let Some(cid) = items::id_of(w, c) else {
                continue;
            };
            let Some(&inv) = store.owned_by(cid).first() else {
                continue;
            };
            if !store.is_container(inv) || store.parent(cid).is_some() {
                continue;
            }
            // Machines that work on their contents are no storage.
            if w.get::<crate::sim::fabricators::FabricatorState>(c)
                .is_some()
                || w.get::<crate::sim::fabricators::DeconstructorState>(c)
                    .is_some()
            {
                continue;
            }
            let accepts = super::nav::interactable(w, me, c)
                && store.container_find_slot(&f, iid, inv).is_some();
            // What the container is told to hold, not what fits into it: a
            // reactor takes fuel rods but nobody stores spent ones there.
            let restricted = store
                .get(inv)
                .and_then(|i| i.container())
                .is_some_and(|k| !k.containable_restrictions.is_empty());
            let belongs = accepts && store.should_be_contained(&f, iid, inv);
            let ident = items::identifier(w, c).unwrap_or_default();
            let tags = items::item_tags(w, c);
            let (primary, secondary, prefs) = match &preferred {
                Some(p) => (
                    p.iter().any(|x| x.primary_matches(&ident, &tags)),
                    p.iter().any(|x| x.secondary_matches(&ident, &tags)),
                    !p.is_empty(),
                ),
                None => (false, false, false),
            };
            let locker = items::has_tag(w, c, "locker");
            let s = container_score(
                accepts, restricted, belongs, primary, secondary, prefs, locker,
            );
            if s > 0.0 {
                scored.push((s, c));
            }
        }
    }
    // Stable: the first of equal scores wins.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, c) in scored {
        let Some(p) = items::world_pos(cx.world, c) else {
            continue;
        };
        let t = to_host_m(cx.world, p, cx.body.sub);
        let node = |n: &Node| n.hull.is_some();
        let opts = super::nav::SeekOptions {
            node: Some(&node),
            ..super::nav::SeekOptions::default()
        };
        let path = cx.nav().find(t, &opts);
        if path.unreachable {
            cx.brain.ignored_items.push(c);
            continue;
        }
        return Some(c);
    }
    None
}
