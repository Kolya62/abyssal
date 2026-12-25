// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people and creatures a mission puts into a submarine of the level
//! (its `Characters` element).
//!
//! Rules: `docs/specs/missions.md` §6.3; the parts of §7.7 that belong to
//! a single character.

use std::sync::Arc;

use abyssal_content::jobs::{InfoIdCounter, Team};
use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::{MtRandom, string_to_int};
use abyssal_sim::sim::events::SpawnPointQuery;
use abyssal_sim::sim::missions::MissionHuman;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::{Element, values};

use super::elements::{amount, flag, float, text};
use super::place::{Place, put_back, random_seed, synced};

/// `SpawnType` flags.
pub const HUMAN: u8 = 1;
/// See [`HUMAN`].
pub const ENEMY: u8 = 2;

/// The characters of a mission in spawn order.
#[derive(Debug, Clone, Default)]
pub struct People {
    /// Everybody.
    pub all: Vec<EntityId>,
    /// Those with `requirekill`.
    pub kill: Vec<EntityId>,
    /// Those with `requirerescue`.
    pub rescue: Vec<EntityId>,
}

/// What the class adds to the shared rules.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rules {
    /// Abandoned outposts: teams, targets and orders (§7.7 step 4).
    pub outpost: bool,
    /// The player may give orders to those who must be rescued.
    pub allow_orders: bool,
    /// The mission was tried before: everybody expects a fight.
    pub tried_before: bool,
}

/// A team name; `None` when absent or unknown.
pub fn team(value: &str) -> Option<Team> {
    [
        ("none", Team::None),
        ("team1", Team::Team1),
        ("team2", Team::Team2),
        ("friendlynpc", Team::FriendlyNpc),
    ]
    .into_iter()
    .find(|(n, _)| n.eq_ignore_ascii_case(value))
    .map(|(_, t)| t)
}

/// A search for a spawn point of an element in submarines like `sub`
/// (`event-actions.md` §6.4).
pub fn query(el: &Element, sub: usize, spawn_type: u8, s: &Place<'_>) -> SpawnPointQuery {
    let list = |name: &str| -> Vec<String> {
        values::identifier_list(text(el, name))
            .map(str::to_owned)
            .collect()
    };
    let ty = s.sub_type(sub).to_owned();
    let subs = if ty.eq_ignore_ascii_case("player") {
        vec![Some(s.main_sub)]
    } else {
        s.all_of(&ty).map(Some).collect()
    };
    SpawnPointQuery {
        subs,
        spawn_type: Some(spawn_type),
        modules: list("moduleflags"),
        tags: list("spawnpointtags"),
        require_tag: false,
        far_from_airlock: flag(el, "asfaraspossible", false),
    }
}

impl People {
    /// Creates the characters of `config` in submarine `sub`. Everybody's
    /// amount is drawn from a generator of the level's seed.
    pub fn create(
        prefab: &MissionPrefab,
        config: &Element,
        sub: usize,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
        rules: Rules,
    ) -> Self {
        let seed = s
            .level
            .map_or_else(|| format!("0{}", prefab.identifier), |l| l.seed.clone());
        let mut rng = MtRandom::new(string_to_int(&seed)).unwrap_or_else(|_| MtRandom::from_u32(0));
        let mut out = Self::default();
        for el in &config.children {
            if flag(el, "multiplayeronly", false) && !sim.is_multiplayer() {
                continue;
            }
            let [min, max] = amount(el);
            let n = rng.next_range(min, max + 1);
            let person = !text(el, "from").is_empty() && !text(el, "identifier").is_empty();
            for _ in 0..n {
                let id = if person {
                    out.human(prefab, el, sub, sim, ids, s, rules)
                } else {
                    out.creature(prefab, el, sub, sim, s)
                };
                let Some(id) = id else { break };
                let id = common(sim, id, el, s);
                out.all.push(id);
                if rules.outpost {
                    out.outpost_rules(sim, id, el, person, rules);
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn human(
        &self,
        prefab: &MissionPrefab,
        el: &Element,
        sub: usize,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
        rules: Rules,
    ) -> Option<EntityId> {
        let (id, from) = (text(el, "identifier"), text(el, "from"));
        let Some(human) = s.content.outposts.npc_sets.find(from, id) else {
            tracing::error!(
                "mission \"{}\": no character \"{id}\" in the NPC set \"{from}\"",
                prefab.identifier
            );
            return None;
        };
        let mut q = query(el, sub, HUMAN, s);
        if q.modules.is_empty() {
            q.modules.clone_from(&human.module_flags);
        }
        if q.tags.is_empty() {
            q.tags.clone_from(&human.spawn_point_tags);
        }
        let found = sim.find_spawn_point(&q);
        let fallback = match found {
            Some((_, p)) => p,
            None => sim.random_room(sub).unwrap_or_default(),
        };
        let point = found.and_then(|(id, p)| {
            let w = sim.waypoints().iter().find(|w| w.id == id)?.clone();
            Some((w, p))
        });
        let wanted = team(text(el, "teamid"));
        let own = match (rules.outpost, wanted) {
            (_, Some(t)) => t,
            (true, None) if flag(el, "requirerescue", false) => Team::FriendlyNpc,
            _ => Team::None,
        };
        // In an outpost they first belong to its team.
        let original = s
            .round_level
            .start_outpost
            .map_or(own, |o| sim.submarine_team(o));
        let mut issues = Vec::new();
        let mut rng = synced(sim);
        let info = crate::round::npcs::npc_info(s.content, human, ids, &mut rng, &mut issues);
        put_back(sim, rng);
        for i in issues {
            tracing::warn!("mission \"{}\": {i}", prefab.identifier);
        }
        let made = sim.spawn_mission_human(
            &s.content.characters,
            MissionHuman {
                prefab: Arc::clone(human),
                info,
                team: original,
                point,
                fallback,
            },
        );
        match made {
            Ok(id) => {
                if own != original {
                    sim.set_mission_team(id, own);
                }
                if let Some(c) = el.attr("color") {
                    sim.set_name_color(id, Some(abyssal_xml::color::parse_color_or_white(c)));
                }
                if s.sub_type(sub).eq_ignore_ascii_case("outpost") {
                    sim.register_outpost_npc(id, &human.identifier);
                }
                Some(id)
            }
            Err(e) => {
                tracing::error!(
                    "mission \"{}\": {}: {e}",
                    prefab.identifier,
                    human.identifier
                );
                None
            }
        }
    }

    fn creature(
        &self,
        prefab: &MissionPrefab,
        el: &Element,
        sub: usize,
        sim: &mut Simulation,
        s: &Place<'_>,
    ) -> Option<EntityId> {
        let species = [text(el, "character"), text(el, "identifier")]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        let at = match sim.find_spawn_point(&query(el, sub, ENEMY, s)) {
            Some((_, p)) => p,
            None => sim.random_room(sub).unwrap_or_default(),
        };
        let seed = random_seed(sim);
        match sim.spawn_creature(&s.content.characters, species, at, &seed) {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::error!("mission \"{}\": \"{species}\": {e}", prefab.identifier);
                None
            }
        }
    }

    /// §7.7 step 4.
    fn outpost_rules(
        &mut self,
        sim: &mut Simulation,
        id: EntityId,
        el: &Element,
        person: bool,
        rules: Rules,
    ) {
        if flag(el, "requirekill", false) {
            self.kill.push(id);
            if person {
                sim.order_to_fight(id);
            }
        }
        if flag(el, "requirerescue", false) {
            self.rescue.push(id);
            sim.set_never_hostile(id);
            if rules.allow_orders && person {
                sim.add_to_crew(id);
            }
        } else if rules.tried_before && person {
            sim.order_to_fight(id);
        }
    }
}

/// "Common init" of §6.3; a husk is another character.
fn common(sim: &mut Simulation, id: EntityId, el: &Element, s: &Place<'_>) -> EntityId {
    if flag(el, "ignorebyai", false) {
        sim.ignored_by_enemies(id);
    }
    let dead = float(el, "playdeadprobability", -1.0);
    if dead >= 0.0 {
        sim.roll_play_dead(id, dead);
    }
    let husk = float(el, "huskprobability", 0.0);
    if husk > 0.0 && super::place::unsynced_range(sim, 0.0, 1.0) <= husk {
        return sim.turn_into_husk(&s.content.characters, id);
    }
    if flag(el, "corpse", false) {
        sim.kill_silently(id);
        sim.keep_corpse(id);
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_names() {
        assert_eq!(team("FriendlyNPC"), Some(Team::FriendlyNpc));
        assert_eq!((team("none"), team("")), (Some(Team::None), None));
    }
}
