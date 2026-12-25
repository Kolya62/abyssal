// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the mission classes know about the round they are played in, and
//! what several of them need: positions for items, spawn points, cargo in
//! the main submarine.
//!
//! Rules: `docs/specs/missions.md` §6.9, §7, Appendix A.

use abyssal_core::random::{MtRandom, random_index};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::{EntityId, Simulation, World};
use abyssal_xml::Element;

use super::elements::{int, item_prefab, text};
use super::positions::{self, Query};
use crate::level::Level;
use crate::round::{RoundContent, RoundLevel};

// Matches original behaviour: mission items lie within this distance (px)
// of their position and this far from the wall (§7.1, §7.5).
const SPREAD: f32 = 100.0;
const WALL_OFFSET: f32 = 30.0;
/// Share of the level's width that open-water places keep from submarines.
const SUB_DISTANCE: f32 = 0.3;

/// The round as a mission sees it.
pub struct Place<'a> {
    /// Content.
    pub content: &'a RoundContent,
    /// The loaded submarines.
    pub records: &'a World,
    /// The level, when there is one.
    pub level: Option<&'a Level>,
    /// The round's level with its outposts.
    pub round_level: &'a RoundLevel,
    /// The main submarine.
    pub main_sub: usize,
    /// Every player submarine.
    pub player_subs: &'a [usize],
    /// Those of the player's team.
    pub own_subs: &'a [usize],
    /// The level is an outpost level.
    pub outpost_level: bool,
    /// The level's difficulty.
    pub difficulty: f32,
    /// How many people play.
    pub players: usize,
}

impl Place<'_> {
    /// A submarine's type as written.
    pub fn sub_type(&self, sub: usize) -> &str {
        self.records
            .submarines
            .get(sub)
            .map_or("", |s| s.sub_type.as_str())
    }

    /// The first loaded submarine of a type.
    pub fn first_of(&self, ty: &str) -> Option<usize> {
        self.all_of(ty).next()
    }

    /// Every loaded submarine of a type.
    pub fn all_of<'s>(&'s self, ty: &'s str) -> impl Iterator<Item = usize> + 's {
        self.records
            .submarines
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.sub_type.eq_ignore_ascii_case(ty))
            .map(|(i, _)| i)
    }

    /// Where the players' characters are (alone: the controlled one).
    pub fn players(&self, sim: &Simulation) -> Vec<[f32; 2]> {
        sim.players()
            .into_iter()
            .filter_map(|c| sim.character_brief(c))
            .filter(|b| b.alive && !b.removed)
            .map(|b| b.position)
            .collect()
    }

    /// World positions of submarines.
    pub fn positions(sim: &Simulation, subs: &[usize]) -> Vec<[f32; 2]> {
        subs.iter()
            .filter_map(|&i| sim.physics().submarine_world_position(i))
            .collect()
    }

    /// The item is in a player submarine, itself or with whoever has it.
    pub fn aboard(&self, sim: &Simulation, item: EntityId) -> bool {
        sim.mission_item(item)
            .and_then(|i| i.sub)
            .is_some_and(|s| self.player_subs.contains(&s))
    }

    /// The minimum distance from the player's submarines of a place of
    /// these types: none for the enclosed kinds in `near`.
    pub fn sub_distance(&self, types: u32, near: &[u32]) -> f32 {
        if near.contains(&types) {
            0.0
        } else {
            self.level.map_or(0.0, |l| l.width as f32 * SUB_DISTANCE)
        }
    }

    /// An item position (Appendix A.2) on the synced stream.
    pub fn item_position(&self, sim: &mut Simulation, types: u32, near: &[u32]) -> [f32; 2] {
        let Some(level) = self.level else {
            return [0.0; 2];
        };
        let subs = Self::positions(sim, self.player_subs);
        let main = Self::positions(sim, &[self.main_sub]);
        let mut rng = synced(sim);
        let q = Query {
            types,
            min_sub_distance: self.sub_distance(types, near),
            player_subs: &subs,
            main_subs: &main,
            filter: None,
        };
        let p = positions::item_position(
            level,
            &q,
            SPREAD,
            WALL_OFFSET,
            &|p| positions::ground_below(sim.world(), level, p, self.player_subs),
            &|p| self.cargo_points(sim, level, p),
            &mut rng,
        );
        put_back(sim, rng);
        p
    }

    /// The cargo waypoints of the submarine a position of interest is in.
    fn cargo_points(&self, sim: &Simulation, level: &Level, at: [f32; 2]) -> Vec<[f32; 2]> {
        let sub = level
            .positions_of_interest
            .iter()
            .find(|p| positions::at(p) == at)
            .and_then(|p| p.submarine);
        sub.map(|s| sim.cargo_points(s)).unwrap_or_default()
    }

    /// Whether an item in `sub` counts as being in a place of the type
    /// (§7.1 "Valid submarine"); `wrecks` = tags a wreck must have.
    pub fn valid_sub(&self, sub: Option<usize>, types: u32, wrecks: &[String]) -> bool {
        const RUIN: u32 = 8;
        const WRECK: u32 = 16;
        const BEACON: u32 = 32;
        const OUTPOST: u32 = 256;
        let Some(s) = sub else {
            return ![RUIN, WRECK, BEACON, OUTPOST].contains(&types);
        };
        let is = |t: &str| self.sub_type(s).eq_ignore_ascii_case(t);
        match types {
            RUIN => is("ruin"),
            WRECK => is("wreck") && (wrecks.is_empty() || self.wreck_has(s, wrecks)),
            BEACON => is("beaconstation"),
            OUTPOST => is("outpost"),
            _ => false,
        }
    }

    /// The wreck's file has one of the mission tags.
    fn wreck_has(&self, sub: usize, tags: &[String]) -> bool {
        let Some(level) = self.level else {
            return false;
        };
        let file = level
            .contents
            .wrecks
            .iter()
            .find(|w| w.submarine == sub)
            .map(|w| w.file.as_str());
        self.content
            .outposts
            .level_subs
            .wrecks
            .iter()
            .filter(|w| file.is_some_and(|f| w.file.stem.eq_ignore_ascii_case(f)))
            .flat_map(|w| &w.mission_tags)
            .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
    }
}

/// The wreck or beacon station for a mission with tags (§6.9): one with a
/// tag in common that suits the difficulty, picked by the level's seed.
/// `files` are in the order of the saved submarines.
pub fn sub_by_tags(
    files: &[&abyssal_content::level_subs::LevelSubFile],
    tags: &[String],
    difficulty: f32,
    seed: &str,
    mission: &str,
) -> Option<String> {
    let tagged: Vec<_> = files
        .iter()
        .copied()
        .filter(|f| {
            tags.is_empty()
                || f.mission_tags
                    .iter()
                    .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
        })
        .collect();
    let fitting: Vec<_> = tagged
        .iter()
        .filter(|f| f.min_difficulty <= difficulty && difficulty <= f.max_difficulty)
        .collect();
    if fitting.is_empty() && !tagged.is_empty() {
        tracing::error!(
            "mission \"{mission}\": no submarine with the tags {tags:?} for the difficulty {difficulty}"
        );
    }
    let mut rng = MtRandom::new(abyssal_core::random::string_to_int(seed)).ok()?;
    random_index(&mut rng, fitting.len()).map(|i| fitting[i].file.stem.clone())
}

/// A copy of the synced stream; [`put_back`] stores it again.
pub fn synced(sim: &Simulation) -> MtRandom {
    sim.world().resource::<SyncedRng>().0.clone()
}

/// Stores the synced stream.
pub fn put_back(sim: &mut Simulation, rng: MtRandom) {
    sim.world_mut().resource_mut::<SyncedRng>().0 = rng;
}

/// A random index on the unsynced stream.
pub fn unsynced_index(sim: &mut Simulation, len: usize) -> Option<usize> {
    random_index(&mut sim.world_mut().resource_mut::<Unsynced>().0, len)
}

/// A whole number from `a` to `b`, both included, on the unsynced stream.
pub fn unsynced_amount(sim: &mut Simulation, [a, b]: [i32; 2]) -> i32 {
    let mut u = sim.world_mut().resource_mut::<Unsynced>();
    abyssal_core::random::range_i32(&mut u.0, a, b.saturating_add(1)).max(0)
}

/// A number in a range on the unsynced stream.
pub fn unsynced_range(sim: &mut Simulation, a: f32, b: f32) -> f32 {
    let mut u = sim.world_mut().resource_mut::<Unsynced>();
    abyssal_core::random::range_f32(&mut u.0, a, b)
}

/// A seed for a creature nobody can know before.
pub fn random_seed(sim: &mut Simulation) -> String {
    unsynced_amount(sim, [0, i32::MAX - 1]).to_string()
}

/// Creates the items of an element and its children in the cargo room of a
/// submarine, each inside its parent (§7.10); returns them.
pub fn spawn_in_cargo(
    sim: &mut Simulation,
    el: &Element,
    sub: usize,
    parent: Option<EntityId>,
    mission: &str,
    out: &mut Vec<EntityId>,
) {
    for _ in 0..int(el, "amount", 1).max(0) {
        let Some(prefab) = item_prefab(sim, el, mission) else {
            return;
        };
        match sim.spawn_mission_cargo(sub, prefab, parent, &[]) {
            Ok(id) => {
                out.push(id);
                for c in &el.children {
                    if !text(c, "identifier").is_empty() || !text(c, "tag").is_empty() {
                        spawn_in_cargo(sim, c, sub, Some(id), mission, out);
                    }
                }
            }
            Err(e) => tracing::error!("mission \"{mission}\": {e}"),
        }
    }
}
