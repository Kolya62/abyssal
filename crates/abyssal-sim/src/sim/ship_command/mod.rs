// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The commander of an AI-controlled submarine: gives the crew its work and
//! decides where the submarine goes.
//!
//! Rules: `docs/specs/ship-command.md`. [`duties`] is the work (§3),
//! [`navigation`] the course (§4, §5), [`guns`] what turrets can reach,
//! [`boarding`] the attack in pods (§7).
//!
//! Orders go through [`Simulation::set_character_order`]. An order the
//! crew's AI has no objective for is taken back and its kind reported once
//! (§10); as soon as the AI knows it, the crew carries it out.

mod boarding;
mod duties;
mod guns;
mod navigation;
mod vessel;

use std::collections::BTreeSet;

use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::hulls::{friendly, teams_friendly};
use super::ai::{conduct, items};
use super::characters::Character;
use super::clock::STEP;
use super::{EntityOrder, Physics, Simulation, SteeringState};
use crate::EntityId;
use duties::Duty;
pub use duties::Work;
use navigation::Navigation;
pub use navigation::State;
pub use vessel::Vessel;

// Matches original behaviour: `ship-command.md` §2.
const DECISION_INTERVAL: f32 = 6.0;
const NAVIGATION_INTERVAL: f32 = 4.0;
/// How close to a patrol position counts as there (px).
pub const CLOSE_ENOUGH: f32 = 7000.0;

/// What a commander starts with.
#[derive(Debug, Clone)]
pub struct CommandSetup {
    /// Who commands.
    pub commander: EntityId,
    /// Everybody who takes orders, the commander included.
    pub crew: Vec<EntityId>,
    /// The submarine.
    pub sub: usize,
    /// Submarines it may attack.
    pub enemies: Vec<usize>,
    /// Patrol positions in order (world px).
    pub patrol: Vec<[f32; 2]>,
    /// See [`CLOSE_ENOUGH`].
    pub close_enough: f32,
    /// It patrols.
    pub may_patrol: bool,
    /// It starts at once.
    pub enabled: bool,
}

/// A commander at work.
#[derive(Debug, Clone)]
struct Command {
    commander: EntityId,
    crew: Vec<EntityId>,
    sub: usize,
    enabled: bool,
    decision_timer: f32,
    navigation_timer: f32,
    /// Length of the last navigation interval.
    since_navigation: f32,
    duties: Vec<Duty>,
    guns: Vec<EntityId>,
    /// The first ammunition was chosen (§6).
    armed: bool,
    helm: Option<EntityId>,
    navigation: Navigation,
    boarding: boarding::Boarding,
    /// Able characters that are not friendly.
    hostiles: Vec<EntityId>,
    /// Who damaged the submarine's walls last.
    attacker: Option<EntityId>,
    /// Order kinds the crew's AI cannot carry out yet.
    missing: BTreeSet<String>,
}

/// The commanders of the round.
#[derive(Resource, Default)]
struct Commands(Vec<Command>);

/// How a commander stands (tests and debugging).
#[derive(Debug, Clone, PartialEq)]
pub struct CommandView {
    /// Who commands now.
    pub commander: EntityId,
    /// What the submarine does.
    pub state: State,
    /// Every duty with its importance and who has it.
    pub duties: Vec<(Work, f32, Option<EntityId>)>,
    /// The patrol positions left, in order.
    pub patrol: Vec<[f32; 2]>,
    /// Where the submarine wants to shoot from.
    pub firing_position: Option<[f32; 2]>,
    /// Who is waiting to board.
    pub boarders: Vec<EntityId>,
    /// Order kinds the crew's AI cannot carry out yet.
    pub missing: Vec<String>,
}

/// Matches original behaviour: a draw on the unsynced stream.
fn draw(world: &mut World, a: f32, b: f32) -> f32 {
    abyssal_core::random::range_f32(&mut world.resource_mut::<super::Unsynced>().0, a, b)
}

/// The submarine a character commands.
pub(crate) fn commanded_by(world: &World, e: Entity) -> Option<usize> {
    let id = items::id_of(world, e)?;
    let list = world.get_resource::<Commands>()?;
    list.0.iter().find(|c| c.commander == id).map(|c| c.sub)
}

fn id_of(world: &World, e: Entity) -> Option<EntityId> {
    items::id_of(world, e)
}

/// Able to act (§3 step 3).
fn active(world: &World, e: Entity) -> bool {
    world
        .get::<Character>(e)
        .is_some_and(|c| c.enabled && !c.removed && c.alive && !c.incapacitated)
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn sub_position(world: &World, sub: usize) -> Option<[f32; 2]> {
    world
        .get_resource::<Physics>()?
        .0
        .submarine_world_position(sub)
}

impl Command {
    /// §4.1: the commander would attack this submarine.
    fn hostile(&self, world: &World, sub: usize) -> bool {
        let Some(me) = items::entity_of(world, self.commander) else {
            return false;
        };
        let team = conduct::sub_team(world, sub);
        conduct::team_hostile(world, me, team)
            || !teams_friendly(super::info::team_of(world, me), team)
    }

    /// §2 step 1: who takes over; false when nobody can.
    fn check_commander(&mut self, world: &World) -> bool {
        let able = |c: &EntityId| {
            items::entity_of(world, *c)
                .and_then(|e| world.get::<Character>(e))
                .is_some_and(|c| !c.removed && c.alive && !c.incapacitated)
        };
        if able(&self.commander) {
            return true;
        }
        let list: Vec<(EntityId, Entity)> = self
            .crew
            .iter()
            .filter(|c| able(c))
            .filter_map(|&c| Some((c, items::entity_of(world, c)?)))
            .collect();
        let captain = list.iter().find(|(_, e)| {
            super::info::info_of(world, *e)
                .and_then(|i| i.job.as_ref())
                .is_some_and(|j| j.prefab.identifier.eq_ignore_ascii_case("captain"))
        });
        let skilled = || {
            list.iter()
                .map(|x| (x, super::info::skill_level(world, x.1, "helm")))
                .reduce(|a, b| if b.1 > a.1 { b } else { a })
                .map(|(x, _)| x)
        };
        match captain.or_else(skilled) {
            Some((c, _)) => {
                tracing::debug!("character {} takes over the command", c.0);
                self.commander = *c;
                true
            }
            None => false,
        }
    }

    /// Everybody able who is not friendly to the commander.
    fn look_for_hostiles(&mut self, world: &World) {
        let Some(me) = items::entity_of(world, self.commander) else {
            return;
        };
        self.hostiles = world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .filter(|&&e| active(world, e) && !friendly(world, me, e))
            .filter_map(|&e| id_of(world, e))
            .collect();
    }

    fn tick(&mut self, sim: &mut Simulation) {
        let dt = STEP as f32;
        if !self.enabled || !self.check_commander(sim.world()) {
            return;
        }
        self.decision_timer -= dt;
        if self.decision_timer <= 0.0 {
            self.look_for_hostiles(sim.world());
            self.decide(sim);
            self.decision_timer = DECISION_INTERVAL * draw(sim.world_mut(), 0.8, 1.2);
        }
        self.board(sim);
        self.navigation.ram_cooldown -= dt;
        self.navigation_timer -= dt;
        if self.navigation_timer <= 0.0 {
            self.navigate(sim, self.since_navigation);
            self.navigation_timer = NAVIGATION_INTERVAL * draw(sim.world_mut(), 0.8, 1.2);
            self.since_navigation = self.navigation_timer;
        }
    }
}

/// One tick of every commander.
pub(crate) fn update(sim: &mut Simulation) {
    let Some(mut all) = sim.world_mut().remove_resource::<Commands>() else {
        return;
    };
    for c in &mut all.0 {
        c.tick(sim);
    }
    sim.world_mut().insert_resource(all);
}

/// A submarine's walls took damage (§5 step 1).
pub(crate) fn wall_damaged(world: &mut World, sub: usize, damage: f32, attacker: Option<EntityId>) {
    if let Some(mut all) = world.get_resource_mut::<Commands>() {
        for c in all.0.iter_mut().filter(|c| c.sub == sub) {
            c.navigation.damaged(damage);
            c.attacker = attacker.or(c.attacker);
        }
    }
}

impl Simulation {
    /// Puts a character in command of its submarine (§1); the number of the
    /// command.
    pub fn add_ship_command(&mut self, setup: CommandSetup) -> usize {
        let duties = duties::create(self, setup.sub, setup.crew.len());
        let guns = duties
            .iter()
            .filter_map(|d| match d.work {
                Work::Gun(g) => Some(g),
                _ => None,
            })
            .collect();
        let helm = duties.iter().find_map(|d| match d.work {
            Work::Steer(h) => Some(h),
            _ => None,
        });
        let boarding = boarding::Boarding::new(self, setup.sub);
        let world = self.world_mut();
        let command = Command {
            boarding,
            navigation: Navigation::new(world, &setup),
            commander: setup.commander,
            crew: setup.crew,
            sub: setup.sub,
            enabled: setup.enabled,
            decision_timer: DECISION_INTERVAL,
            navigation_timer: 0.0,
            since_navigation: 0.0,
            duties,
            guns,
            armed: false,
            helm,
            hostiles: Vec::new(),
            attacker: None,
            missing: BTreeSet::new(),
        };
        let mut all = world.get_resource_or_init::<Commands>();
        all.0.push(command);
        all.0.len() - 1
    }

    /// Lets a commander start or pause.
    pub fn enable_ship_command(&mut self, command: usize, on: bool) {
        if let Some(mut all) = self.world_mut().get_resource_mut::<Commands>()
            && let Some(c) = all.0.get_mut(command)
        {
            c.enabled = on;
        }
    }

    /// Who damaged the submarine's walls since the last call.
    pub fn take_ship_attacker(&mut self, command: usize) -> Option<EntityId> {
        let mut all = self.world_mut().get_resource_mut::<Commands>()?;
        all.0.get_mut(command)?.attacker.take()
    }

    /// The crew stops fighting and stays where it is (§8).
    pub fn stop_ship_command_fighting(&mut self, command: usize) {
        let world = self.world_mut();
        let Some(mut all) = world.remove_resource::<Commands>() else {
            return;
        };
        if let Some(c) = all.0.get_mut(command) {
            c.navigation.stop_fighting();
            let here = sub_position(world, c.sub);
            let helm = c.helm.and_then(|h| items::entity_of(world, h));
            if let Some(mut s) = helm.and_then(|h| world.get_mut::<SteeringState>(h)) {
                s.ram_timer = 0.0;
                s.set_maintain_position();
                if let Some(p) = here {
                    s.hold(p);
                }
            }
        }
        world.insert_resource(all);
    }

    /// How a commander stands.
    pub fn ship_command(&self, command: usize) -> Option<CommandView> {
        let c = self.world().get_resource::<Commands>()?.0.get(command)?;
        Some(CommandView {
            commander: c.commander,
            state: c.navigation.state,
            duties: c
                .duties
                .iter()
                .map(|d| (d.work, d.importance, d.who))
                .collect(),
            patrol: c.navigation.patrol.clone(),
            firing_position: c.navigation.firing_position(),
            boarders: c.boarding.pending.clone(),
            missing: c.missing.iter().cloned().collect(),
        })
    }
}
