// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event targets: explicit targets per tag, stored predicates, waypoint
//! tags, the per-tag cache and its invalidation.
//!
//! Rules: `docs/specs/events.md` §9.4.

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Entity, World};

use super::world::{self as w, Requirements};
use crate::EntityId;

/// An entity an event can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// A character.
    Character(Entity),
    /// An item.
    Item(Entity),
    /// A hull.
    Hull(Entity),
    /// A structure.
    Structure(Entity),
    /// A waypoint (not an ECS entity; never removed).
    WayPoint(EntityId),
    /// A loaded submarine by index.
    Submarine(usize),
}

impl Target {
    /// The ECS entity, if it is one.
    pub fn entity(self) -> Option<Entity> {
        match self {
            Self::Character(e) | Self::Item(e) | Self::Hull(e) | Self::Structure(e) => Some(e),
            Self::WayPoint(_) | Self::Submarine(_) => None,
        }
    }

    /// The character entity.
    pub fn character(self) -> Option<Entity> {
        match self {
            Self::Character(e) => Some(e),
            _ => None,
        }
    }

    /// The item entity.
    pub fn item(self) -> Option<Entity> {
        match self {
            Self::Item(e) => Some(e),
            _ => None,
        }
    }

    /// The same target as a status-effect target (conditionals, effects).
    pub(crate) fn effect_target(self) -> Option<crate::sim::effects::Target> {
        use crate::sim::effects::Target as T;
        Some(match self {
            Self::Character(e) => T::Character(e),
            Self::Item(e) => T::Item(e),
            Self::Hull(e) => T::Hull(e),
            Self::Structure(e) => T::Structure(e),
            Self::WayPoint(_) | Self::Submarine(_) => return None,
        })
    }
}

/// A stored target predicate (dynamic `TagAction` criteria, §9.25).
#[derive(Debug, Clone, PartialEq)]
pub enum Predicate {
    /// Players passing the character filter.
    Player(Requirements),
    /// AI-controlled humans.
    Bot(Requirements),
    /// Traitors, or (`false`) players and bots of the crew who are none; `players`: only them.
    Traitor {
        /// Those who are, or those who are not.
        are: bool,
        /// No bots.
        players: bool,
        /// The filter.
        filter: Requirements,
    },
    /// Whom a traitor event takes for loyal: of a team, or any player.
    Loyal {
        /// The traitor's team.
        team: Option<abyssal_content::jobs::Team>,
    },
    /// Structures with a prefab identifier.
    StructureIdentifier(String, Requirements),
    /// Structures with a special tag.
    StructureSpecialTag(String, Requirements),
    /// Items with a prefab identifier.
    ItemIdentifier(String, Requirements),
    /// Items with a tag.
    ItemTag(String, Requirements),
    /// Hulls.
    Hull(Requirements),
    /// Hulls whose room name contains the text.
    HullName(String, Requirements),
    /// Submarines of a type (empty = any).
    Submarine(String, Requirements),
}

impl Predicate {
    /// Every entity of the predicate's kind that matches, in list order.
    pub fn evaluate(&self, world: &World, out: &mut Vec<Target>) {
        match self {
            Self::Player(_) | Self::Bot(_) | Self::Traitor { .. } | Self::Loyal { .. } => {
                for e in w::characters(world) {
                    if self.matches(world, Target::Character(e)) {
                        out.push(Target::Character(e));
                    }
                }
            }
            Self::StructureIdentifier(..) | Self::StructureSpecialTag(..) => {
                for e in w::structures(world) {
                    if self.matches(world, Target::Structure(e)) {
                        out.push(Target::Structure(e));
                    }
                }
            }
            Self::ItemIdentifier(..) | Self::ItemTag(..) => {
                for e in w::items(world) {
                    if self.matches(world, Target::Item(e)) {
                        out.push(Target::Item(e));
                    }
                }
            }
            Self::Hull(_) | Self::HullName(..) => {
                for e in w::hulls(world) {
                    if self.matches(world, Target::Hull(e)) {
                        out.push(Target::Hull(e));
                    }
                }
            }
            Self::Submarine(..) => {
                for s in 0..w::submarine_count(world) {
                    if self.matches(world, Target::Submarine(s)) {
                        out.push(Target::Submarine(s));
                    }
                }
            }
        }
    }

    /// Whether one entity matches.
    pub fn matches(&self, world: &World, t: Target) -> bool {
        match (self, t) {
            (Self::Player(r), Target::Character(e)) => {
                w::is_player(world, e) && r.character_filter(world, e)
            }
            (Self::Bot(r), Target::Character(e)) => {
                w::is_bot(world, e) && r.character_filter(world, e) && r.module_ok(world, t)
            }
            (
                Self::Traitor {
                    are,
                    players,
                    filter,
                },
                Target::Character(e),
            ) => {
                let team = crate::sim::info::team_of(world, e);
                let crew = matches!(
                    team,
                    abyssal_content::jobs::Team::Team1 | abyssal_content::jobs::Team::Team2
                );
                (w::is_player(world, e) || !players && w::is_bot(world, e))
                    && super::traitors::is_traitor(world, e) == *are
                    && (*are || crew)
                    && filter.character_filter(world, e)
            }
            (Self::Loyal { team }, Target::Character(e)) => super::traitors::loyal(world, e, *team),
            (Self::StructureIdentifier(id, r), Target::Structure(e)) => {
                w::structure_identifier(world, e).is_some_and(|s| s.eq_ignore_ascii_case(id))
                    && r.general(world, t)
            }
            (Self::StructureSpecialTag(tag, r), Target::Structure(e)) => {
                w::structure_special_tag(world, e).is_some_and(|s| s.eq_ignore_ascii_case(tag))
                    && r.general(world, t)
            }
            (Self::ItemIdentifier(id, r), Target::Item(e)) => {
                w::item_identifier(world, e).is_some_and(|s| s.eq_ignore_ascii_case(id))
                    && r.valid_item(world, e)
            }
            (Self::ItemTag(tag, r), Target::Item(e)) => {
                w::item_has_tag(world, e, tag) && r.valid_item(world, e)
            }
            (Self::Hull(r), Target::Hull(_)) => r.general(world, t),
            (Self::HullName(name, r), Target::Hull(e)) => {
                let lower = name.to_lowercase();
                w::hull_room_name(world, e).is_some_and(|n| n.to_lowercase().contains(&lower))
                    && r.general(world, t)
            }
            (Self::Submarine(ty, r), Target::Submarine(s)) => {
                (ty.is_empty()
                    || w::submarine_type(world, s).is_some_and(|x| x.eq_ignore_ascii_case(ty)))
                    && r.general(world, t)
            }
            _ => false,
        }
    }
}

/// The targets of one scripted event.
#[derive(Debug, Default)]
pub struct Targets {
    /// Explicit targets per tag (lower-cased).
    explicit: HashMap<String, Vec<Target>>,
    /// Stored predicates per tag.
    predicates: HashMap<String, Vec<Predicate>>,
    /// Cached lookups per tag.
    cache: HashMap<String, Vec<Target>>,
    /// Initial target counts per tag.
    initial: HashMap<String, usize>,
    /// Player count at the last cache check.
    players: usize,
    /// Bot count at the last cache check.
    bots: usize,
    /// The players' characters when the cache was checked last.
    known: Vec<Entity>,
    /// Whether the counts were recorded once.
    counted: bool,
    /// The cache must be dropped at the next check.
    pub invalidate: bool,
    /// A spawned entity that matters (§9.4.3).
    pub new_spawn: bool,
}

fn key(tag: &str) -> String {
    tag.to_lowercase()
}

impl Targets {
    /// Adds an explicit target (§9.4.1).
    pub fn add(&mut self, tag: &str, t: Target) {
        if tag.is_empty() {
            return;
        }
        let k = key(tag);
        let list = self.explicit.entry(k.clone()).or_default();
        if !list.contains(&t) {
            list.push(t);
        }
        match self.cache.get_mut(&k) {
            Some(c) => {
                if !c.contains(&t) {
                    c.push(t);
                }
            }
            None => {
                let copy = list.clone();
                self.cache.insert(k.clone(), copy);
            }
        }
        if !self.initial.contains_key(&k) {
            let n = self.cache.get(&k).map_or(0, Vec::len);
            self.initial.insert(k, n);
        }
    }

    /// Everything that explicitly targets `from` targets `to` as well.
    pub(super) fn inherit(&mut self, from: Entity, to: Target) {
        let tags: Vec<String> = self
            .explicit
            .iter()
            .filter(|(_, l)| l.iter().any(|t| t.entity() == Some(from)))
            .map(|(k, _)| k.clone())
            .collect();
        for tag in tags {
            self.add(&tag, to);
        }
    }

    /// Removes an explicit target.
    pub fn remove(&mut self, tag: &str, t: Target) {
        let k = key(tag);
        if let Some(l) = self.explicit.get_mut(&k) {
            l.retain(|x| *x != t);
        }
        if let Some(l) = self.cache.get_mut(&k) {
            l.retain(|x| *x != t);
        }
    }

    /// Adds a predicate and drops the tag's cache.
    pub fn add_predicate(&mut self, tag: &str, p: Predicate) {
        let k = key(tag);
        self.predicates.entry(k.clone()).or_default().push(p);
        self.cache.remove(&k);
    }

    /// Drops the explicit list, cache and predicates of a tag (the initial
    /// amount stays).
    pub fn remove_tag(&mut self, tag: &str) {
        if tag.is_empty() {
            return;
        }
        let k = key(tag);
        self.explicit.remove(&k);
        self.cache.remove(&k);
        self.predicates.remove(&k);
    }

    /// Whether any predicate is stored under any tag.
    pub fn predicates(&self) -> impl Iterator<Item = &Predicate> {
        self.predicates.values().flatten()
    }

    /// Every explicitly tagged character (finish clean-up, §9.5).
    pub fn explicit_characters(&self) -> Vec<Entity> {
        let mut out = Vec::new();
        for l in self.explicit.values() {
            for t in l {
                if let Target::Character(e) = t
                    && !out.contains(e)
                {
                    out.push(*e);
                }
            }
        }
        out
    }

    /// Initial target count of a tag (0 if never resolved).
    pub fn initial_count(&self, tag: &str) -> usize {
        self.initial.get(&key(tag)).copied().unwrap_or(0)
    }

    /// `GetTargets(tag)` (§9.4.2).
    pub fn get(&mut self, world: &World, tag: &str) -> Vec<Target> {
        if tag.is_empty() {
            return Vec::new();
        }
        let k = key(tag);
        if let Some(c) = self.cache.get(&k) {
            if c.iter().any(|t| w::removed(world, *t)) {
                self.cache.clear();
            } else {
                return c.clone();
            }
        }
        let mut out: Vec<Target> = self
            .explicit
            .get(&k)
            .map(|l| {
                l.iter()
                    .copied()
                    .filter(|t| !w::removed(world, *t))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(ps) = self.predicates.get(&k) {
            for p in ps {
                let mut found = Vec::new();
                p.evaluate(world, &mut found);
                for t in found {
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
            }
        }
        out.extend(
            w::waypoints_with_tag(world, &k)
                .into_iter()
                .map(Target::WayPoint),
        );
        for e in w::outpost_npcs(world, &k) {
            let t = Target::Character(e);
            if !w::removed(world, t) && !out.contains(&t) {
                out.push(t);
            }
        }
        self.cache.insert(k.clone(), out.clone());
        self.initial.entry(k).or_insert(out.len());
        out
    }

    /// The cache check at the start of an event update (§9.4.3).
    pub fn check_cache(&mut self, world: &World) {
        let (players, bots) = w::player_and_bot_counts(world);
        let known = w::players(world);
        let changed =
            self.counted && (players != self.players || bots != self.bots || known != self.known);
        let removed = self
            .cache
            .values()
            .any(|l| l.iter().any(|t| w::removed(world, *t)));
        if changed || self.invalidate || self.new_spawn || removed || !self.counted {
            self.cache.clear();
            self.invalidate = false;
            self.new_spawn = false;
        }
        self.players = players;
        self.bots = bots;
        self.known = known;
        self.counted = true;
    }

    /// An entity was spawned (§9.4.3).
    pub fn on_spawned(&mut self, world: &World, t: Target) {
        if self.new_spawn {
            return;
        }
        if let Target::Character(e) = t
            && w::is_outpost_npc(world, e)
        {
            self.new_spawn = true;
            return;
        }
        if self.predicates().any(|p| p.matches(world, t)) {
            self.new_spawn = true;
        }
    }
}
