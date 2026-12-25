// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A round in which two teams fight each other: whose the submarines are, and the rules that differ
//! from every other round.
//!
//! Rules: `docs/specs/net-pvp.md` §2. Who wins is the matter of the combat mission.

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Resource, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::items::entity_of;
use crate::sim::components::{EntityOrder, SubIndex};
use crate::sim::crew::orders::Order;
use crate::sim::info::{Crew, SubAccess};
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::supplies::SupplySubs;

/// How long a body lies when people come back (s).
pub(crate) const CORPSE_DELAY: f32 = 60.0;

/// The order that lets a bot look for enemies in their submarine too.
const ASSAULT: &str = "assaultenemy";

/// The rules of a round between two teams.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Duel {
    /// The submarine of the second team; none if both crews are in an outpost.
    pub second_sub: Option<usize>,
    /// There are monsters.
    pub monsters: bool,
    /// How much of every stun a human does not feel (0–1).
    pub stun_resist: f32,
    /// People come back.
    pub respawning: bool,
    /// The points that win.
    pub win_score: i32,
    /// The sonar shows roughly where the other submarine is.
    pub track: bool,
}

/// What events gave the teams since the last call of [`Simulation::take_scores`].
#[derive(Resource, Debug, Default)]
struct Scores(Vec<(Team, i32)>);

/// The duel, if the round is one.
pub(crate) fn duel(world: &World) -> Option<&Duel> {
    world.get_resource::<Duel>()
}

/// Nothing may appear by itself: a duel without monsters.
pub(crate) fn no_monsters(world: &World) -> bool {
    duel(world).is_some_and(|d| !d.monsters)
}

/// People come back in this duel, so bodies vanish soon and leave nothing.
pub(crate) fn bodies_vanish(world: &World) -> bool {
    duel(world).is_some_and(|d| d.respawning)
}

/// A team of players: the first one, and in a duel the second one too.
pub(crate) fn plays(world: &World, team: Team) -> bool {
    team == Team::Team1 || team == Team::Team2 && duel(world).is_some()
}

/// The main submarine of a team: the second one is the second team's.
pub(crate) fn home_of(world: &World, team: Team) -> Option<usize> {
    let second = duel(world)
        .filter(|_| team == Team::Team2)
        .and_then(|d| d.second_sub);
    second.or_else(|| super::events::actions::main_sub(world))
}

/// The main submarines of the round.
pub(crate) fn main_subs(world: &World) -> impl Iterator<Item = usize> {
    let first = super::events::actions::main_sub(world);
    let second = duel(world).and_then(|d| d.second_sub);
    [first, second].into_iter().flatten()
}

/// An event gives a team points.
pub(crate) fn score(world: &mut World, team: Team, amount: i32) {
    world
        .get_resource_or_insert_with(Scores::default)
        .0
        .push((team, amount));
}

impl Simulation {
    /// Makes the round a duel: `main` and all that came with it belong to the first team, the
    /// second submarine and its own to the second, their radios too.
    pub fn begin_duel(&mut self, main: Option<usize>, duel: Duel) {
        self.world_mut().resource_mut::<Crew>().pvp = true;
        for (sub, team) in [(main, Team::Team1), (duel.second_sub, Team::Team2)] {
            if let Some(sub) = sub {
                self.give_submarine(sub, team);
            }
        }
        self.world_mut().insert_resource(duel);
    }

    /// The duel, if the round is one.
    #[must_use]
    pub fn duel(&self) -> Option<&Duel> {
        duel(self.world())
    }

    /// Gives a submarine and the ones that came with it to a team.
    fn give_submarine(&mut self, sub: usize, team: Team) {
        let world = self.world_mut();
        let own = |parent: Option<usize>, i: usize| i == sub || parent == Some(sub);
        let mut mine = Vec::new();
        let mut access = world.resource_mut::<SubAccess>();
        for (i, s) in access.0.iter_mut().enumerate() {
            if own(s.parent, i) {
                s.team = team;
                mine.push(i);
            }
        }
        if let Some(mut supplies) = world.get_resource_mut::<SupplySubs>() {
            for i in &mine {
                if let Some(s) = supplies.0.get_mut(*i) {
                    s.team = team;
                }
            }
        }
        let items = world.resource::<EntityOrder>().items.clone();
        for e in items {
            if !{ world.get::<SubIndex>(e) }.is_some_and(|s| mine.contains(&s.0)) {
                continue;
            }
            let Some(mut parts) = world.get_mut::<LogicParts>(e) else {
                continue;
            };
            for part in &mut parts.0 {
                if let Logic::Wifi(radio) = &mut part.kind {
                    team.name().clone_into(&mut radio.team);
                }
            }
        }
    }

    /// Tunes a radio to a team: the ones people carry do not talk to the other side.
    pub fn set_radio_team(&mut self, item: EntityId, team: Team) {
        super::crew::edit_chat_wifi(self.world_mut(), item, |radio| {
            team.name().clone_into(&mut radio.team);
        });
    }

    /// The main submarine of a team.
    #[must_use]
    pub fn home_submarine(&self, team: Team) -> Option<usize> {
        home_of(self.world(), team)
    }

    /// The points events have given since the last call.
    pub fn take_scores(&mut self) -> Vec<(Team, i32)> {
        { self.world_mut().get_resource_mut::<Scores>() }
            .map(|mut s| std::mem::take(&mut s.0))
            .unwrap_or_default()
    }
}

/// Somebody who fights in a duel.
#[derive(Debug, Clone, PartialEq)]
pub struct Fighter {
    /// The character.
    pub id: EntityId,
    /// Their team.
    pub team: Team,
    /// Where they are.
    pub sub: Option<usize>,
    /// Neither unconscious nor bound to be.
    pub able: bool,
}

impl Simulation {
    /// The living of both teams.
    #[must_use]
    pub fn fighters(&self) -> Vec<Fighter> {
        { self.character_briefs().into_iter() }
            .filter(|b| b.alive && !b.removed && matches!(b.team, Team::Team1 | Team::Team2))
            .map(|b| Fighter {
                id: b.id,
                team: b.team,
                sub: b.sub,
                able: !b.incapacitated,
            })
            .collect()
    }

    /// Who killed somebody.
    #[must_use]
    pub fn killer(&self, dead: EntityId) -> Option<EntityId> {
        let healths = self
            .world()
            .get_resource::<super::characters::health::Healths>()?;
        healths.0.get(&dead)?.cause_of_death.as_ref()?.killer
    }

    /// The number of a person's info, by which clients know bots.
    #[must_use]
    pub fn info_number(&self, id: EntityId) -> Option<u16> {
        self.character_info(id).map(|i| i.id)
    }

    /// Sends the bots among these against the enemy wherever they are, if nobody has told them to
    /// already.
    pub fn send_bots_to_fight(&mut self, who: &[Fighter]) {
        let Some(prefab) = self.order_prefabs().get(ASSAULT).cloned() else {
            return;
        };
        for f in who {
            let world = self.world();
            let bot = entity_of(world, f.id).is_some_and(|e| {
                super::npcs::has_human_ai(world, e) && !super::net::players::is_player(world, e)
            });
            let orders = self.character_orders(f.id);
            let told = orders.iter().any(|o| o.identifier() == ASSAULT);
            if bot && !told {
                self.set_character_order(f.id, Order::new(prefab.clone()), true);
            }
        }
    }
}

impl Simulation {
    /// Lets somebody choose more talents.
    pub fn add_talent_points(&mut self, id: EntityId, amount: i32) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, id)
            && let Some(mut info) = world.get_mut::<super::info::Info>(e)
        {
            info.0.add_talent_points(amount);
        }
    }
}
