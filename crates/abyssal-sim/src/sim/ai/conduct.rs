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

use std::collections::HashMap;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::items;
use crate::sim::characters::Ragdoll;
use crate::sim::interaction::reach::Spaces;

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
    world
        .get::<Ragdoll>(e)
        .and_then(|r| r.sub)
        .or_else(|| super::targets::item_sub(world, items::root_of(world, e)))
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

/// World position of a character (collider) or item.
pub fn position(world: &World, e: Entity) -> Option<[f32; 2]> {
    items::world_pos(world, e)
}

/// "Can see the target" (through windows): a ray between the two world
/// positions that no wall blocks. Approximation: one ray between the
/// centres (ai-human.md §6.9).
pub fn can_see(world: &World, from: [f32; 2], to: [f32; 2], sub: Option<usize>) -> bool {
    let spaces = Spaces::capture(world);
    let a = spaces.to_solver(from, sub);
    let b = spaces.to_solver(to, sub);
    !super::nav::blocked(world, a, b, false)
}

/// The character `seer` can see `target`.
pub fn sees(world: &World, seer: Entity, target: Entity) -> bool {
    match (position(world, seer), position(world, target)) {
        (Some(a), Some(b)) => can_see(world, a, b, sub_of(world, seer)),
        _ => false,
    }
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
    // Pets that attack when provoked: hook (no pets yet).
    let mut r = record_mut(world, e);
    if r.hostile_teams.contains(&team) {
        return false;
    }
    r.hostile_teams.push(team);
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
