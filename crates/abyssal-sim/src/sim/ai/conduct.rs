// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the human AI remembers about characters' conduct: criminals,
//! characters acting offensively, the teams a bot considers hostile and its
//! ceasefire; plus the shared facts the reactions ask for (security jobs,
//! line of sight, connected submarines, submarine teams).
//!
//! Rules: docs/specs/ai-human.md §6.1 step 9, §6.5.1 step 8 (criminal and
//! offensive marks), §6.8 (hostile teams, ceasefire), §6.9 (security).
//!
//! Design: kept in a resource keyed by character entity, not in the
//! controller, because friendliness (§6.1) is asked about bots whose
//! controller is taken out of [`super::HumanAis`] while they decide.

use abyssal_core::collections::HashMap;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::items;
use super::objectives::combat::Mode;
use crate::sim::characters::Ragdoll;

// Matches original behaviour: the security jobs (ai-human.md §6.9).
const SECURITY_JOBS: [&str; 3] = [
    "securityofficer",
    "vipsecurityofficer",
    "outpostsecurityofficer",
];

/// The conduct record of one character.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// Misbehaved earlier: guards react to any further offence.
    pub criminal: bool,
    /// Acted offensively: arrests confiscate weapons too.
    pub acting_offensively: bool,
    /// Teams this (human-AI) character considers hostile (§6.8).
    pub hostile_teams: Vec<Team>,
    /// Ceasefire: hostile teams and faction hostility are ignored.
    pub ceasefire: bool,
    /// Marking the player team hostile is not allowed (rescue targets).
    pub never_mark_player_team: bool,
    /// Escorted by a mission (`missions.md` §7.8).
    pub escorted: bool,
    /// An escortee that is an enemy in disguise.
    pub hostile_escortee: bool,
    /// What an event's `CombatAction` made of this character.
    pub event_combat: Option<EventCombat>,
}

/// The behaviour a `CombatAction` leaves on its NPC for good
/// (`event-actions.md` §10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventCombat {
    /// An instigator: attacking it is no offence, and guards leave the
    /// matter alone.
    pub instigator: bool,
    /// How guards react to its attacks (`None` = not at all).
    pub guard_reaction: Option<Mode>,
    /// How others react, and how it reacts to attacks it witnesses.
    pub witness_reaction: Option<Mode>,
}

/// Conduct records by character entity.
#[derive(Resource, Debug, Default, Clone)]
pub struct Conduct(pub HashMap<Entity, Record>);

fn record(world: &World, e: Entity) -> Option<&Record> {
    world.get_resource::<Conduct>().and_then(|c| c.0.get(&e))
}

fn record_mut(world: &mut World, e: Entity) -> bevy_ecs::world::Mut<'_, Record> {
    if !world.contains_resource::<Conduct>() {
        world.insert_resource(Conduct::default());
    }
    let conduct = world.resource_mut::<Conduct>();
    bevy_ecs::world::Mut::map_unchanged(conduct, |c| c.0.entry(e).or_default())
}

/// The character is a criminal.
pub fn is_criminal(world: &World, e: Entity) -> bool {
    record(world, e).is_some_and(|r| r.criminal)
}

/// Marks the character a criminal.
pub fn mark_criminal(world: &mut World, e: Entity) {
    record_mut(world, e).criminal = true;
}

/// The character has acted offensively.
pub fn acting_offensively(world: &World, e: Entity) -> bool {
    record(world, e).is_some_and(|r| r.acting_offensively)
}

/// Marks the character as acting offensively.
pub fn mark_offensive(world: &mut World, e: Entity) {
    record_mut(world, e).acting_offensively = true;
}

/// The character's event combat behaviour.
pub fn event_combat(world: &World, e: Entity) -> Option<EventCombat> {
    record(world, e).and_then(|r| r.event_combat)
}

/// Gives the character an event combat behaviour.
pub fn set_event_combat(world: &mut World, e: Entity, behaviour: EventCombat) {
    record_mut(world, e).event_combat = Some(behaviour);
}

/// An instigator of an event fight.
pub fn is_instigator(world: &World, e: Entity) -> bool {
    event_combat(world, e).is_some_and(|c| c.instigator)
}

/// The character is escorted by a mission.
pub fn is_escorted(world: &World, e: Entity) -> bool {
    record(world, e).is_some_and(|r| r.escorted)
}

/// Marks an escorted character.
pub fn set_escorted(world: &mut World, e: Entity) {
    record_mut(world, e).escorted = true;
}

/// The character is a hostile escortee.
pub fn is_hostile_escortee(world: &World, e: Entity) -> bool {
    record(world, e).is_some_and(|r| r.hostile_escortee)
}

/// Marks a hostile escortee.
pub fn set_hostile_escortee(world: &mut World, e: Entity) {
    record_mut(world, e).hostile_escortee = true;
}

/// The character has a ceasefire.
pub fn ceasefire(world: &World, e: Entity) -> bool {
    record(world, e).is_some_and(|r| r.ceasefire)
}

/// Sets the ceasefire of a character.
pub fn set_ceasefire(world: &mut World, e: Entity, on: bool) {
    record_mut(world, e).ceasefire = on;
}

/// `IsTeamHostile` (§6.8): the team is in the character's hostile list
/// and there is no ceasefire.
pub fn team_hostile(world: &World, e: Entity, team: Team) -> bool {
    record(world, e).is_some_and(|r| !r.ceasefire && r.hostile_teams.contains(&team))
}

/// Removes a team from the character's hostile list.
pub fn clear_hostile_team(world: &mut World, e: Entity, team: Team) {
    record_mut(world, e).hostile_teams.retain(|t| *t != team);
}

/// Forbids (or allows) marking the player team hostile for a character.
pub fn set_never_mark_player_team(world: &mut World, e: Entity, on: bool) {
    record_mut(world, e).never_mark_player_team = on;
}

/// A security officer (§6.9): one of the three security jobs.
pub fn is_security(world: &World, e: Entity) -> bool {
    crate::sim::info::info_of(world, e)
        .and_then(|i| i.job.as_ref())
        .is_some_and(|j| {
            SECURITY_JOBS
                .iter()
                .any(|s| j.identifier().eq_ignore_ascii_case(s))
        })
}

/// The submarine a character or item is in.
pub fn sub_of(world: &World, e: Entity) -> Option<usize> {
    // An item somebody carries is where its carrier is.
    let root = items::root_of(world, e);
    world
        .get::<Ragdoll>(root)
        .and_then(|r| r.sub)
        .or_else(|| super::targets::item_sub(world, root))
}

/// The submarine of the linked-sub family root (outpost modules and
/// shuttles carry their parent's index).
fn family(world: &World, sub: usize) -> usize {
    let mut at = sub;
    for _ in 0..16 {
        match world
            .get_resource::<crate::sim::info::SubAccess>()
            .and_then(|a| a.0.get(at))
            .and_then(|s| s.parent)
        {
            Some(p) if p != at => at = p,
            _ => break,
        }
    }
    at
}

/// Submarine `sub` belongs to the linked family of `root`.
pub(crate) fn part_of(world: &World, sub: usize, root: usize) -> bool {
    family(world, sub) == family(world, root)
}

/// `GetConnectedSubs().Contains(b)`: the same submarine, a docked one (any
/// depth) or one of the same linked family. Outside (`None`) is connected
/// to nothing.
pub fn subs_connected(world: &World, a: Option<usize>, b: Option<usize>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if a == b || family(world, a) == family(world, b) {
        return true;
    }
    world
        .get_resource::<crate::sim::docking::DockedSubs>()
        .is_some_and(|d| d.connected(a).contains(&b))
}

/// The team a submarine belongs to: its own team, else friendly NPCs for
/// an outpost.
pub fn sub_team(world: &World, sub: usize) -> Team {
    let Some(info) = world
        .get_resource::<crate::sim::info::SubAccess>()
        .and_then(|a| a.0.get(sub))
    else {
        return Team::None;
    };
    if info.team == Team::None && info.outpost {
        Team::FriendlyNpc
    } else {
        info.team
    }
}

/// Who killed a character, if anybody did.
pub fn killer_of(world: &World, dead: Entity) -> Option<Entity> {
    let id = items::id_of(world, dead)?;
    let killer = world
        .get_resource::<crate::sim::characters::health::Healths>()?
        .0
        .get(&id)?
        .cause_of_death
        .as_ref()?
        .killer?;
    items::entity_of(world, killer)
}

/// Two characters of the same team, both able to act (the crew a bot shares
/// its work with).
pub fn fellow(world: &World, a: Entity, b: Entity) -> bool {
    crate::sim::info::team_of(world, a) == crate::sim::info::team_of(world, b)
        && world
            .get::<crate::sim::characters::Character>(b)
            .is_some_and(|c| c.enabled && c.alive && !c.incapacitated && !c.removed)
}

/// The character may use the items of submarine `sub`: its own team's, or a
/// friendly outpost for friendly NPCs.
pub fn may_use(world: &World, e: Entity, sub: usize) -> bool {
    let (mine, team) = (crate::sim::info::team_of(world, e), sub_team(world, sub));
    let outpost = world
        .get_resource::<crate::sim::info::SubAccess>()
        .and_then(|a| a.0.get(sub))
        .is_some_and(|i| i.outpost);
    team == mine
        || (mine == Team::FriendlyNpc && outpost && super::hulls::teams_friendly(mine, team))
}

/// How well a bot fights (`ai-objectives.md` §10.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FightStats {
    /// Aim speed (≥ 0.01).
    pub aim_speed: f32,
    /// Aim accuracy (0…1).
    pub aim_accuracy: f32,
    /// It fetches weapons no farther than this (px).
    pub find_weapons_range: f32,
}

impl Default for FightStats {
    fn default() -> Self {
        Self {
            aim_speed: 1.0,
            aim_accuracy: 1.0,
            find_weapons_range: f32::INFINITY,
        }
    }
}

/// The values of an outpost NPC's prefab; crew bots aim perfectly.
pub fn fight_stats(world: &World, e: Entity) -> FightStats {
    world
        .get::<crate::sim::npcs::OutpostNpc>(e)
        .map_or_else(FightStats::default, |n| n.fight)
}

/// World position of a character (collider) or item.
pub fn position(world: &World, e: Entity) -> Option<[f32; 2]> {
    items::world_pos(world, e)
}

/// The character `seer` can see `target` (a character or an item).
pub fn sees(world: &World, seer: Entity, target: Entity) -> bool {
    if world.get::<Ragdoll>(target).is_some() {
        return super::rays::sees_character(world, seer, target, false);
    }
    match (super::rays::eye(world, seer), position(world, target)) {
        (Some(from), Some(to)) => super::rays::clear(
            world,
            from,
            (to, super::enemy::perception::sub_of(world, target)),
            items::id_of(world, target),
        ),
        _ => false,
    }
}

/// `seer` can see the character `target`, also through door windows and
/// glass: how witnesses look (`ai-human.md` §6.9).
pub fn witnesses(world: &World, seer: Entity, target: Entity) -> bool {
    super::rays::sees_character(world, seer, target, true)
}

/// Distance between two entities (px), infinite when unknown.
pub fn distance(world: &World, a: Entity, b: Entity) -> f32 {
    match (position(world, a), position(world, b)) {
        (Some(p), Some(q)) => (p[0] - q[0]).hypot(p[1] - q[1]),
        _ => f32::INFINITY,
    }
}

/// `TryMarkTeamAsHostile` (§6.8) for a human-AI character. Returns true
/// when the team was newly added.
pub fn try_mark_team_hostile(world: &mut World, e: Entity, team: Team) -> bool {
    let own = crate::sim::info::team_of(world, e);
    // Player-team characters never turn on another team.
    if matches!(own, Team::Team1 | Team::Team2) {
        return false;
    }
    if team == own {
        return false;
    }
    if team == Team::Team1 {
        if own == Team::FriendlyNpc && crate::sim::npcs::team1_outpost_level(world) {
            return false;
        }
        if record(world, e).is_some_and(|r| r.never_mark_player_team) {
            return false;
        }
    }
    crate::sim::pets::owner_turns_hostile(world, e, team);
    let mut r = record_mut(world, e);
    if r.hostile_teams.contains(&team) {
        return false;
    }
    r.hostile_teams.push(team);
    if own == Team::FriendlyNpc && crate::sim::npcs::outpost_of_others(world) {
        crate::sim::events::effect_events::announce_hostility(world);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_default_to_innocent() {
        let mut world = World::new();
        let e = world.spawn_empty().id();
        assert!(!is_criminal(&world, e));
        mark_criminal(&mut world, e);
        assert!(is_criminal(&world, e));
        assert!(!acting_offensively(&world, e));
    }

    #[test]
    fn ceasefire_hides_hostile_teams() {
        let mut world = World::new();
        let e = world.spawn_empty().id();
        record_mut(&mut world, e).hostile_teams.push(Team::Team1);
        assert!(team_hostile(&world, e, Team::Team1));
        set_ceasefire(&mut world, e, true);
        assert!(!team_hostile(&world, e, Team::Team1));
    }
}
