// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Thefts: an item taken into a character inventory (`ItemTaken`) is
//! noticed by cameras and NPCs that can see the thief; the first witness
//! warns, security arrests (with an abort condition that fetches the item
//! back), others call the closest guard. The item and its contents become
//! stolen during the round; the campaign is told (reputation loss when
//! noticed).
//!
//! Rules: docs/specs/ai-human.md §6.7 "Item theft"; docs/specs/reputation.md
//! §4.3 (flags, stolen during round).
//!
//! Design: the illegitimate flag is runtime data the campaign hands over
//! ([`Simulation::set_illegitimate_items`]); the inventory reports every
//! take with its user ([`crate::sim::inventory::InventoryEvent::Taken`]),
//! queued here and answered in the AI stage, where the controllers are.

use abyssal_core::collections::HashSet;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::objectives::combat::{Abort, Mode};
use super::reactions::{CombatOptions, is_player, trigger_security};
use super::{HumanAis, conduct, items};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::characters::Character;
use crate::sim::crew::CrewState;
use crate::sim::interaction::ItemInteract;

// Matches original behaviour: theft constants (ai-human.md §6.7).
/// Range of cameras and NPCs that notice a theft (px).
const NOTICE_RANGE: f32 = 1000.0;
/// Tags of items bots may take in emergencies without stealing.
const EMERGENCY_TAGS: [&str; 4] = [
    "oxygensource",
    "fireextinguisher",
    "lightdiving",
    "deepdiving",
];

/// Items that are illegitimate to take (`reputation.md` §4.3), by game id.
#[derive(Resource, Debug, Default, Clone)]
pub struct Illegitimate(pub HashSet<EntityId>);

/// Items stolen during the round.
#[derive(Resource, Debug, Default, Clone)]
pub struct Stolen(pub HashSet<EntityId>);

/// Takes reported by the inventory: (item, user), in order.
#[derive(Resource, Debug, Default, Clone)]
pub struct TakenQueue(pub Vec<(EntityId, EntityId)>);

/// Queues a take (called by the inventory flush).
pub fn queue_take(world: &mut World, item: EntityId, user: EntityId) {
    if let Some(mut q) = world.get_resource_mut::<TakenQueue>() {
        q.0.push((item, user));
    }
}

/// The item is illegitimate.
pub fn illegitimate(world: &World, item: Entity) -> bool {
    let Some(id) = items::id_of(world, item) else {
        return false;
    };
    world
        .get_resource::<Illegitimate>()
        .is_some_and(|s| s.0.contains(&id))
}

/// Illegitimate in `owner`'s hands: worn handcuffs do not count
/// (`IsItemIllegitimate`).
pub fn illegitimate_for(world: &World, owner: Entity, item: Entity) -> bool {
    illegitimate(world, item)
        && !(items::has_tag(world, item, "handlocker") && items::held(world, owner).contains(&item))
}

/// The character carries an illegitimate item (any depth).
pub fn carries_illegitimate(world: &World, e: Entity) -> bool {
    items::inventory_items(world, e)
        .into_iter()
        .any(|i| illegitimate(world, i))
}

/// What comes out of an item belongs to whom the item belonged to.
pub(crate) fn same_owner(world: &mut World, from: Entity, new: Entity) {
    let ids = items::id_of(world, from).zip(items::id_of(world, new));
    let Some((from, new)) = ids else { return };
    if let Some(mut s) = world.get_resource_mut::<Illegitimate>()
        && s.0.contains(&from)
    {
        s.0.insert(new);
    }
    if let Some(mut s) = world.get_resource_mut::<Stolen>()
        && s.0.contains(&from)
    {
        s.0.insert(new);
    }
}

/// Items inside an item, recursively.
fn contents(world: &World, item: Entity) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut stack = items::contained(world, item);
    while let Some(i) = stack.pop() {
        if out.contains(&i) || out.len() > 4096 {
            continue;
        }
        out.push(i);
        stack.extend(items::contained(world, i));
    }
    out
}

/// Answers the queued takes (AI stage).
pub(crate) fn process(world: &mut World) {
    let queue = world
        .get_resource_mut::<TakenQueue>()
        .map(|mut q| std::mem::take(&mut q.0))
        .unwrap_or_default();
    for (item, user) in queue {
        if let (Some(i), Some(u)) = (items::entity_of(world, item), items::entity_of(world, user))
            && world.get::<Character>(u).is_some()
        {
            item_taken(world, i, u);
        }
    }
}

fn level_resource(world: &World, item: Entity) -> bool {
    world
        .get::<ItemInteract>(item)
        .is_some_and(|ii| ii.components.iter().any(|c| c.name == "levelresource"))
}

/// The thief's submarine (and the connected ones) has a fire.
fn fire_nearby(world: &World, sub: usize) -> bool {
    let mut q = world.try_query::<(&crate::sim::water::HullState, &crate::sim::fire::HullFires)>();
    q.as_mut().is_some_and(|q| {
        q.iter(world).any(|(h, f)| {
            !f.real.is_empty() && conduct::subs_connected(world, Some(sub), Some(h.sub))
        })
    })
}

/// The thief's submarine (and the connected ones) has a fixable leak.
fn leak_nearby(world: &World, sub: usize) -> bool {
    let mut q = world.try_query::<(&crate::sim::walls::BreachGap, &crate::sim::water::GapState)>();
    q.as_mut().is_some_and(|q| {
        q.iter(world).any(|(b, g)| {
            g.open > 0.0
                && !g.links.is_empty()
                && world
                    .get::<crate::sim::walls::WallState>(b.wall)
                    .is_some_and(|w| w.max_health > 0.0)
                && conduct::subs_connected(world, Some(sub), Some(g.sub))
        })
    })
}

/// `ItemTaken` (§6.7): `thief` took `item` into a character inventory.
pub fn item_taken(world: &mut World, item: Entity, thief: Entity) {
    if level_resource(world, item) {
        return;
    }
    let thief_bot = !is_player(world, thief)
        && world
            .get_resource::<HumanAis>()
            .is_some_and(|a| a.0.contains_key(&thief));
    if thief_bot
        && EMERGENCY_TAGS
            .iter()
            .any(|t| items::has_tag(world, item, t))
    {
        return;
    }
    let thief_team = crate::sim::info::team_of(world, thief);
    // Using a bot as a mule: the item went into a same-team character's
    // inventory.
    let root = items::root_of(world, item);
    if illegitimate(world, item)
        && root != thief
        && world.get::<Character>(root).is_some()
        && crate::sim::info::team_of(world, root) == thief_team
    {
        conduct::mark_criminal(world, thief);
    }
    let inner = contents(world, item);
    let found = illegitimate(world, item) || inner.iter().any(|&i| illegitimate(world, i));
    let mut noticed = false;
    if found && thief_team != Team::FriendlyNpc {
        noticed = notice(world, item, thief);
    } else if let Some(&first) = inner.iter().find(|&&i| illegitimate(world, i)) {
        item_taken(world, first, thief);
    }
    let Some(id) = items::id_of(world, item) else {
        return;
    };
    if world
        .get_resource::<Stolen>()
        .is_some_and(|s| s.0.contains(&id))
    {
        return;
    }
    let mut ids = vec![id];
    ids.extend(inner.iter().filter_map(|&i| items::id_of(world, i)));
    if let Some(mut s) = world.get_resource_mut::<Stolen>() {
        s.0.extend(ids.iter().copied());
    }
    if let Some(by) = world.get::<Character>(thief).map(|c| c.id) {
        crate::sim::campaign::push_event(
            world,
            crate::sim::campaign::CampaignEvent::ItemStolen {
                item: id,
                identifier: items::identifier(world, item).unwrap_or_default(),
                contents: ids[1..].to_vec(),
                thief: by,
                noticed,
            },
        );
    }
}

/// A search found a stolen item on somebody who keeps it: the outpost holds
/// it against the crew.
pub fn found_on(world: &mut World, item: Entity, thief: Entity) {
    let (Some(id), Some(by)) = (items::id_of(world, item), items::id_of(world, thief)) else {
        return;
    };
    crate::sim::campaign::push_event(
        world,
        crate::sim::campaign::CampaignEvent::ItemStolen {
            item: id,
            identifier: items::identifier(world, item).unwrap_or_default(),
            contents: Vec::new(),
            thief: by,
            noticed: true,
        },
    );
}

/// Cameras and characters noticing a theft. Returns whether anybody did.
fn notice(world: &mut World, item: Entity, thief: Entity) -> bool {
    let Some(thief_pos) = conduct::position(world, thief) else {
        return false;
    };
    let thief_sub = conduct::sub_of(world, thief);
    let mut noticed = false;
    // Cameras of the thief's submarine.
    let cameras: Vec<Entity> = world
        .resource::<crate::sim::EntityOrder>()
        .items
        .clone()
        .into_iter()
        .filter(|&c| items::has_tag(world, c, "camera"))
        .collect();
    for camera in cameras {
        let sub = super::targets::item_sub(world, camera);
        if sub.is_none() || sub != thief_sub {
            continue;
        }
        let Some(p) = items::world_pos(world, camera) else {
            continue;
        };
        if (p[0] - thief_pos[0]).hypot(p[1] - thief_pos[1]) > NOTICE_RANGE
            || !super::rays::character_seen_from(world, (p, sub), thief, true)
        {
            continue;
        }
        noticed = true;
        let team = sub.map_or(Team::None, |s| conduct::sub_team(world, s));
        if call_any_guard(world, team, item, thief) {
            break;
        }
    }
    // Characters.
    let in_sub = thief_sub;
    let fire = in_sub.is_some_and(|s| fire_nearby(world, s));
    let leak = in_sub.is_some_and(|s| leak_nearby(world, s));
    let chars = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    let mut spoke = false;
    for other in chars {
        if other == thief {
            continue;
        }
        if !minds(world, other, thief) {
            continue;
        }
        if fire && items::has_tag(world, item, "fireextinguisher") {
            continue;
        }
        if leak && items::has_tag(world, item, "diving") {
            continue;
        }
        if items::has_tag(world, item, "handcuffs")
            && (items::worn(world, thief).contains(&item)
                || items::held(world, thief).contains(&item))
        {
            continue;
        }
        noticed = true;
        if !spoke {
            if let Some(id) = world.get::<Character>(other).map(|c| c.id) {
                let delay = super::nav::rand(world, 0.5, 1.0);
                super::say(world, id, "dialogstealwarning", &[], delay, 10.0);
            }
            spoke = true;
        }
        if !arrest(world, other, item, thief) {
            let team = crate::sim::info::team_of(world, other);
            call_any_guard(world, team, item, thief);
        }
    }
    noticed
}

/// A player pulled out a plant of another team, or poured its water away
/// (§6.7): the outpost minds, somebody complains, one guard comes.
pub(crate) fn plant_uprooted(world: &mut World, planter: Entity, offender: Entity) {
    let Some(sub) = super::targets::item_sub(world, planter) else {
        return;
    };
    let team = crate::sim::info::team_of(world, offender);
    if team == conduct::sub_team(world, sub) || !is_player(world, offender) {
        return;
    }
    crate::sim::campaign::push_event(
        world,
        crate::sim::campaign::CampaignEvent::PlantUprooted { sub },
    );
    let chars = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    let mut spoke = false;
    for other in chars {
        if other == offender || !minds(world, other, offender) {
            continue;
        }
        if !spoke {
            super::vandalism::watch(world, other, offender);
            if let Some(id) = world.get::<Character>(other).map(|c| c.id) {
                let delay = super::nav::rand(world, 0.5, 1.0);
                super::say(world, id, "dialogplantuprooted", &[], delay, 10.0);
            }
            spoke = true;
        }
        let arrest = |world: &mut World, officer| {
            trigger_security(
                world,
                officer,
                offender,
                Some(Mode::Arrest),
                CombatOptions::default(),
            )
        };
        if !arrest(world, other) {
            let team = crate::sim::info::team_of(world, other);
            // One guard at a time.
            if guards_by_distance(world, team, offender)
                .into_iter()
                .any(|o| arrest(world, o))
            {
                return;
            }
        }
    }
}

/// An unhurt bot with a job and of another team that sees the offender.
fn minds(world: &World, other: Entity, offender: Entity) -> bool {
    crate::sim::info::team_of(world, other) != crate::sim::info::team_of(world, offender)
        && world
            .get::<Character>(other)
            .is_some_and(|c| c.alive && !c.incapacitated && !c.removed && c.stun <= 0.0)
        && crate::sim::info::info_of(world, other).is_some_and(|i| i.job.is_some())
        && world.resource::<HumanAis>().0.contains_key(&other)
        && !is_player(world, other)
        && conduct::distance(world, other, offender) <= NOTICE_RANGE
        && conduct::witnesses(world, other, offender)
}

/// The theft arrest of one security officer (the theft's own trigger).
fn arrest(world: &mut World, officer: Entity, item: Entity, thief: Entity) -> bool {
    // An "inspect everyone" request to the find-thieves loop: hook (no
    // pat-down loop yet).
    let criminal = conduct::is_criminal(world, thief);
    trigger_security(
        world,
        officer,
        thief,
        Some(Mode::Arrest),
        CombatOptions {
            delay: None,
            abort: Abort::StolenItem { item, criminal },
            allow_hold_fire: !criminal,
            speak_warnings: !criminal,
        },
    )
}

/// "Call the others": the security officers of `team` in order of
/// distance to the thief; the first that accepts.
fn call_any_guard(world: &mut World, team: Team, item: Entity, thief: Entity) -> bool {
    guards_by_distance(world, team, thief)
        .into_iter()
        .any(|o| arrest(world, o, item, thief))
}

/// The characters of a team, the nearest to `thief` first.
pub(super) fn guards_by_distance(world: &World, team: Team, thief: Entity) -> Vec<Entity> {
    let mut officers: Vec<(f32, Entity)> = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&c| crate::sim::info::team_of(world, c) == team)
        .map(|c| (conduct::distance(world, c, thief), c))
        .collect();
    officers.sort_by(|a, b| a.0.total_cmp(&b.0));
    officers.into_iter().map(|(_, o)| o).collect()
}

impl Simulation {
    /// The end of a round (`round-flow.md` §9.1 step 1): whoever of the crew
    /// is still aboard somebody else's submarine or outpost drops what is
    /// stolen there. Returns the dropped items.
    pub fn drop_stolen_goods(&mut self) -> Vec<EntityId> {
        let world = self.world();
        let crew = world
            .get_resource::<CrewState>()
            .map(|s| s.members.clone())
            .unwrap_or_default();
        let mut goods = Vec::new();
        for id in crew {
            let Some(e) = items::entity_of(world, id) else {
                continue;
            };
            let abroad = conduct::sub_of(world, e).is_some_and(|s| {
                conduct::sub_team(world, s) != crate::sim::info::team_of(world, e)
            });
            if !abroad {
                continue;
            }
            for i in items::inventory_items(world, e) {
                if illegitimate(world, i)
                    && let Some(item) = items::id_of(world, i)
                {
                    goods.push((item, id));
                }
            }
        }
        for &(item, holder) in &goods {
            self.drop_item(item, Some(holder));
        }
        goods.into_iter().map(|(i, _)| i).collect()
    }

    /// Sets the items that are illegitimate to take (`reputation.md` §4.3:
    /// not allowed to steal, spawned in a non-player outpost or sub, and
    /// the level's outpost is not the player team's).
    pub fn set_illegitimate_items(&mut self, ids: impl IntoIterator<Item = EntityId>) {
        let set: HashSet<EntityId> = ids.into_iter().collect();
        self.world_mut().insert_resource(Illegitimate(set));
    }

    /// Makes one item legitimate (a theft paid for at round end).
    pub fn clear_illegitimate(&mut self, id: EntityId) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<Illegitimate>() {
            s.0.remove(&id);
        }
    }

    /// The item is illegitimate to take.
    pub fn item_illegitimate(&self, id: EntityId) -> bool {
        self.world()
            .get_resource::<Illegitimate>()
            .is_some_and(|s| s.0.contains(&id))
    }

    /// The item was stolen during the round.
    pub fn item_stolen(&self, id: EntityId) -> bool {
        self.world()
            .get_resource::<Stolen>()
            .is_some_and(|s| s.0.contains(&id))
    }

    /// The character is a criminal in the eyes of the AI.
    pub fn ai_criminal(&self, id: EntityId) -> bool {
        let world = self.world();
        items::entity_of(world, id).is_some_and(|e| conduct::is_criminal(world, e))
    }

    /// The teams a human-AI character considers hostile (`ai-human.md`
    /// §6.8).
    pub fn ai_hostile_teams(&self, id: EntityId) -> Vec<Team> {
        let world = self.world();
        items::entity_of(world, id)
            .and_then(|e| world.get_resource::<conduct::Conduct>()?.0.get(&e))
            .map(|r| r.hostile_teams.clone())
            .unwrap_or_default()
    }

    /// Sets a character's ceasefire (`ai-human.md` §6.8).
    pub fn set_ai_ceasefire(&mut self, id: EntityId, on: bool) {
        let world = self.world_mut();
        if let Some(e) = items::entity_of(world, id) {
            conduct::set_ceasefire(world, e, on);
        }
    }
}
