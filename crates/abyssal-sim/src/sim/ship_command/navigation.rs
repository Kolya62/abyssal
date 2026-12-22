// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the submarine goes (`ship-command.md` §4, §5).

use bevy_ecs::prelude::{Entity, World};

use super::guns::{reaches_area, reaches_point, weight};
use super::{Command, CommandSetup, distance, draw, sub_position};
use crate::physics::category;
use crate::sim::ai::{conduct, items};
use crate::sim::level::LevelState;
use crate::sim::machines::autopilot::{SubMotion, node_visible};
use crate::sim::repair_tool::pick::{PickFilter, closest};
use crate::sim::water::HullState;
use crate::sim::weapons::turret::{self, Gun};
use crate::sim::{EntityOrder, Physics, Simulation, SteeringState, SubIndex};

// Matches original behaviour: `ship-command.md` §4, §5.
const RAM_COUNTDOWN: f32 = 17.5;
const RAM_TIME: f32 = 50.0;
const RAM_COOLDOWN: f32 = 120.0;
const RAM_NEAR: f32 = 1500.0;
const RAM_FAR: f32 = 8500.0;
const AGGRO: f32 = 7000.0;
const FORGET: f32 = 40_000.0;
const POINTS: usize = 20;
const REFRESH: f32 = 60.0;
const FORCE_CHANGE: f32 = 60.0;
const THERE: f32 = 500.0;
const RANGE_SHARE: f32 = 0.8;
const NO_GUNS_RANGE: f32 = 1000.0;
const LEAST_WEIGHT: f32 = 0.1;
const VOLUME_SHARE: f32 = 100_000.0;
const DAMAGE_HASTE: f32 = 0.05;
const BOARDING_COVER: f32 = 10.0;

/// What the submarine does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing.
    Stationary,
    /// It goes from one patrol position to the next.
    Patrol,
    /// It rams its enemy.
    Ram,
    /// It looks for a good place to shoot from.
    Firing,
    /// It looks for a good place to launch boarding pods from.
    Boarding,
    /// It is there, and the boarders leave one after the other.
    Launching,
}

/// A place to shoot from.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Position {
    /// The enemy and the direction: the same place later on.
    key: (usize, usize),
    at: [f32; 2],
    cover: f32,
    danger: f32,
}

impl Position {
    fn priority(&self) -> f32 {
        self.cover / self.danger
    }
}

/// The course of a submarine.
#[derive(Debug, Clone)]
pub(super) struct Navigation {
    pub state: State,
    pub patrol: Vec<[f32; 2]>,
    pub ram_cooldown: f32,
    close_enough: f32,
    may_patrol: bool,
    enemies: Vec<usize>,
    ram_countdown: f32,
    refresh: f32,
    force: f32,
    positions: Vec<Position>,
    current: Option<Position>,
    tried: Vec<(usize, usize)>,
}

impl Navigation {
    pub fn new(world: &mut World, setup: &CommandSetup) -> Self {
        Self {
            state: State::Stationary,
            patrol: setup.patrol.clone(),
            ram_cooldown: 0.0,
            close_enough: setup.close_enough,
            may_patrol: setup.may_patrol,
            enemies: setup.enemies.clone(),
            ram_countdown: RAM_COUNTDOWN * draw(world, 0.9, 1.1),
            refresh: 0.0,
            force: FORCE_CHANGE,
            positions: Vec::new(),
            current: None,
            tried: Vec::new(),
        }
    }

    pub fn damaged(&mut self, damage: f32) {
        self.refresh -= damage * DAMAGE_HASTE;
    }

    pub fn enemies(&self) -> &[usize] {
        &self.enemies
    }

    /// The places are looked for again.
    pub fn look_again(&mut self) {
        self.refresh = 0.0;
    }

    pub fn stop_fighting(&mut self) {
        self.patrol.clear();
        self.enemies.clear();
        self.state = State::Stationary;
    }

    pub fn firing_position(&self) -> Option<[f32; 2]> {
        self.current
            .filter(|_| {
                matches!(
                    self.state,
                    State::Firing | State::Boarding | State::Launching
                )
            })
            .map(|p| p.at)
    }

    /// §5 step 3 and 4: the next place among the known ones.
    fn choose(&mut self, here: [f32; 2], dt: f32) -> Option<Position> {
        if self.positions.is_empty() {
            return None;
        }
        let tried = |n: &mut Self| {
            if let Some(c) = n.current
                && !n.tried.contains(&c.key)
            {
                n.tried.push(c.key);
            }
        };
        self.force -= dt;
        if self.force < 0.0 {
            tried(self);
            self.force = FORCE_CHANGE;
        } else if self.current.is_some_and(|c| distance(c.at, here) < THERE) {
            tried(self);
        }
        let mean = self.positions.iter().map(Position::priority).sum::<f32>()
            / self.positions.len() as f32;
        let best = |list: &mut dyn Iterator<Item = &Position>| {
            list.fold(None::<Position>, |a, p| match a {
                Some(b) if !(p.priority() > b.priority() || b.priority().is_nan()) => Some(b),
                _ => Some(*p),
            })
        };
        let new = |p: &&Position| !self.tried.contains(&p.key);
        let start_over = self.current.is_none()
            || self.tried.len() > self.positions.len() / 2
            || self
                .positions
                .iter()
                .filter(new)
                .all(|p| p.priority() < mean);
        self.current = if start_over {
            let p = best(&mut self.positions.iter());
            self.tried.clear();
            p
        } else {
            best(&mut self.positions.iter().filter(new))
        };
        self.current
    }
}

/// A turret with its place in its submarine.
type Placed = (Gun, [f32; 2], Option<usize>);

fn placed(world: &mut World, list: &[Entity]) -> Vec<Placed> {
    list.iter()
        .filter_map(|&e| {
            let gun = turret::gun(world, e)?;
            let at = items::world_pos(world, e)?;
            Some((gun, at, world.get::<SubIndex>(e).map(|s| s.0)))
        })
        .collect()
}

/// Turrets of a submarine that are not hardpoints.
fn turrets_of(world: &World, sub: usize) -> Vec<Entity> {
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| {
            world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub)
                && items::has_tag(world, e, "turret")
                && !items::has_tag(world, e, "hardpoint")
                && world
                    .get::<crate::sim::interaction::ItemInteract>(e)
                    .is_none_or(|i| !i.non_interactable)
        })
        .collect()
}

/// Rooms of a submarine: centre in the world, size, volume.
pub(super) fn rooms(world: &World, sub: usize) -> Vec<([f32; 2], [f32; 2], f32)> {
    let origin = crate::sim::weapons::sub_origin(world, sub);
    world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&h| world.get::<HullState>(h))
        .filter(|h| h.sub == sub)
        .map(|h| {
            let c = h.rect.center();
            (
                [origin[0] + c[0], origin[1] + c[1]],
                [h.rect.w as f32, h.rect.h as f32],
                h.volume(),
            )
        })
        .collect()
}

/// Nothing solid between two points except these submarines.
fn free_line(world: &World, from: [f32; 2], to: [f32; 2], subs: &[Option<usize>]) -> bool {
    let physics = &world.resource::<Physics>().0;
    let ignored: Vec<_> = subs
        .iter()
        .flatten()
        .filter_map(|&s| physics.submarine_body(s))
        .collect();
    let filter = PickFilter {
        mask: Some(category::LEVEL | category::WALL),
        ignore_sensors: true,
        ignored: &ignored,
        custom: &|_, _| true,
        allow_inside: false,
    };
    let point = |p: [f32; 2]| abyssal_physics::Vec2::new(p[0] * 0.01, p[1] * 0.01);
    closest(physics.solver(), point(from), point(to), &filter)
        .0
        .is_none()
}

/// Open water inside the level.
fn open_water(world: &World, p: [f32; 2], own: usize) -> bool {
    if let Some(l) = world.get_resource::<LevelState>() {
        let inside = (0.0..=l.info.width).contains(&p[0]) && (0.0..=l.info.height).contains(&p[1]);
        if !inside || l.runtime.as_ref().is_some_and(|r| r.inside_wall(p)) {
            return false;
        }
    }
    let physics = &world.resource::<Physics>().0;
    !(0..physics.submarine_count()).any(|s| {
        s != own
            && physics
                .submarine_world_position(s)
                .zip(physics.submarine_borders(s))
                .is_some_and(|(at, b)| {
                    let (x, y) = (p[0] - at[0], p[1] - at[1]);
                    (b.x as f32..=(b.x + b.w) as f32).contains(&x)
                        && ((b.y - b.h) as f32..=b.y as f32).contains(&y)
                })
    })
}

impl Command {
    fn closest_enemy(&self, world: &World) -> Option<(usize, [f32; 2], f32)> {
        let here = sub_position(world, self.sub)?;
        self.navigation
            .enemies
            .iter()
            .filter(|&&s| self.hostile(world, s))
            .filter_map(|&s| {
                let p = sub_position(world, s)?;
                Some((s, p, distance(p, here)))
            })
            .reduce(|a, b| if b.2 < a.2 { b } else { a })
    }

    /// Its turrets, or the launchers when it wants to board.
    fn own_guns(&self, world: &World) -> Vec<Entity> {
        let list = if self.navigation.state == State::Boarding {
            &self.boarding.launchers
        } else {
            &self.guns
        };
        list.iter()
            .filter_map(|&g| items::entity_of(world, g))
            .collect()
    }

    /// One step (§4); `dt` = the length of the interval before.
    pub(super) fn navigate(&mut self, sim: &mut Simulation, dt: f32) {
        let world = sim.world_mut();
        let Some(helm) = self.helm.and_then(|h| items::entity_of(world, h)) else {
            return;
        };
        if self.navigation.enemies.is_empty() || world.get::<SteeringState>(helm).is_none() {
            return;
        }
        self.choose_attack(sim);
        let world = sim.world_mut();
        match self.navigation.state {
            State::Stationary => {
                set_ram_timer(world, helm, 0.0);
                if self.navigation.may_patrol {
                    self.navigation.state = State::Patrol;
                }
            }
            State::Patrol => self.patrol(world, helm),
            State::Ram => self.ram(world, helm, dt),
            State::Firing => self.go_firing(world, helm, dt),
            State::Boarding => {
                let there = sub_position(world, self.sub)
                    .zip(self.navigation.current)
                    .is_some_and(|(here, c)| distance(c.at, here) <= THERE);
                if there {
                    self.navigation.state = State::Launching;
                    self.send_boarder(sim);
                } else {
                    self.go_firing(world, helm, dt);
                }
            }
            State::Launching => {
                if let Some(p) = self.navigation.current
                    && let Some(mut s) = world.get_mut::<SteeringState>(helm)
                {
                    s.hold(p.at);
                }
                self.wait_for_launch(sim, dt);
            }
        }
    }

    /// §4.1.
    fn choose_attack(&mut self, sim: &mut Simulation) {
        let world = sim.world_mut();
        if self.navigation.state == State::Ram {
            return;
        }
        let Some((enemy, _, d)) = self.closest_enemy(world) else {
            return;
        };
        // Matches original behaviour: with a launcher it never does
        // anything else, whether anybody can board or not.
        if !self.boarding.launchers.is_empty() {
            if self.navigation.state != State::Boarding && self.boarding.pending.is_empty() {
                self.navigation.look_again();
                self.navigation.tried.clear();
                if self.gather_boarders(sim) {
                    self.navigation.state = State::Boarding;
                }
            }
            return;
        }
        let armed = self
            .own_guns(world)
            .into_iter()
            .any(|e| turret::gun(world, e).is_some_and(|g| g.powered));
        if armed {
            self.navigation.state = State::Firing;
            return;
        }
        let moves = {
            let physics = &world.resource::<Physics>().0;
            physics
                .submarine_body(enemy)
                .and_then(|b| physics.solver().body(b))
                .is_some_and(|b| b.body_type() == abyssal_physics::BodyType::Dynamic)
        };
        if moves && self.navigation.ram_cooldown <= 0.0 {
            if d < AGGRO {
                self.navigation.state = State::Ram;
            } else if d < FORGET {
                self.navigation.state = if self.navigation.may_patrol {
                    State::Patrol
                } else {
                    State::Stationary
                };
            }
        }
    }

    fn patrol(&mut self, world: &mut World, helm: Entity) {
        let n = &mut self.navigation;
        if !n.may_patrol || n.patrol.is_empty() {
            n.state = State::Stationary;
            return;
        }
        if n.patrol.len() > 1
            && sub_position(world, self.sub)
                .is_some_and(|p| distance(p, n.patrol[0]) < n.close_enough)
        {
            n.patrol.rotate_left(1);
        }
        go(world, helm, n.patrol[0]);
    }

    fn ram(&mut self, world: &mut World, helm: Entity, dt: f32) {
        let target = self.closest_enemy(world);
        let n = &mut self.navigation;
        if let Some((_, p, d)) = target {
            go(world, helm, p);
            if d > RAM_NEAR && d < RAM_FAR {
                let running = world
                    .get::<SteeringState>(helm)
                    .is_some_and(|s| s.ram_timer > 0.0);
                if running {
                    return;
                }
                if n.ram_cooldown <= 0.0 {
                    n.ram_countdown -= dt;
                    if n.ram_countdown <= 0.0 {
                        set_ram_timer(world, helm, RAM_TIME);
                        n.ram_countdown = RAM_COUNTDOWN * draw(world, 0.9, 1.1);
                        n.ram_cooldown = RAM_COOLDOWN;
                    }
                    return;
                }
            }
        }
        set_ram_timer(world, helm, 0.0);
        n.state = State::Stationary;
    }

    /// §5.
    fn go_firing(&mut self, world: &mut World, helm: Entity, dt: f32) {
        self.navigation.refresh -= dt;
        if self.navigation.refresh < 0.0 || self.navigation.positions.is_empty() {
            self.navigation.positions = self.firing_positions(world);
            self.navigation.refresh = REFRESH * draw(world, 1.0, 1.2);
        }
        let Some(here) = sub_position(world, self.sub) else {
            return;
        };
        let Some(target) = self.navigation.choose(here, dt) else {
            return;
        };
        go(world, helm, target.at);
        let (size, velocity) = {
            let physics = &world.resource::<Physics>().0;
            let b = physics.submarine_borders(self.sub);
            (
                b.map_or([0.0; 2], |b| [b.w as f32, b.h as f32]),
                physics.submarine_velocity(self.sub),
            )
        };
        let motion = SubMotion {
            position: here,
            velocity: [velocity.x, velocity.y],
            size,
        };
        let inside = (target.at[0] - here[0]).abs() < size[0] / 2.0
            && (target.at[1] - here[1]).abs() < size[1] / 2.0;
        if (inside
            || distance(target.at, here) < THERE
            || node_visible(world, &motion, target.at, Some(self.sub)))
            && let Some(mut s) = world.get_mut::<SteeringState>(helm)
        {
            s.hold(target.at);
        }
    }

    /// §5 step 1.
    fn firing_positions(&self, world: &mut World) -> Vec<Position> {
        let Some(here) = sub_position(world, self.sub) else {
            return Vec::new();
        };
        let list = self.own_guns(world);
        let own = placed(world, &list);
        let range = if own.is_empty() {
            NO_GUNS_RANGE
        } else {
            own.iter().map(|g| g.0.range * RANGE_SHARE).sum::<f32>() / own.len() as f32
        };
        let enemies: Vec<usize> = self
            .navigation
            .enemies
            .iter()
            .copied()
            .filter(|&s| self.hostile(world, s))
            .collect();
        let mut theirs = Vec::new();
        for &s in &enemies {
            let list = turrets_of(world, s);
            theirs.extend(placed(world, &list));
        }
        let world = &*world;
        let mut out: Vec<Position> = Vec::new();
        for s in enemies {
            let (Some(at), Some(b)) = (
                sub_position(world, s),
                world.resource::<Physics>().0.submarine_borders(s),
            ) else {
                continue;
            };
            let value = self.target_weight(world, s);
            // Matches original behaviour: the sum so far, at every room.
            let eager = self.navigation.state == State::Boarding && value > LEAST_WEIGHT;
            let rooms = rooms(world, s);
            for i in 0..POINTS {
                let angle = i as f32 / POINTS as f32 * std::f32::consts::TAU;
                let dir = [angle.cos(), angle.sin()];
                let p = [
                    at[0] + dir[0] * (b.w as f32 / 2.0 + range),
                    at[1] + dir[1] * (b.h as f32 / 2.0 + range),
                ];
                if !open_water(world, p, self.sub) {
                    continue;
                }
                // Everything as if the submarine were there.
                let moved = [here[0] - p[0], here[1] - p[1]];
                let mut cover = 0.0;
                for (gun, place, sub) in &own {
                    for (centre, size, volume) in &rooms {
                        let seen = [centre[0] + moved[0], centre[1] + moved[1]];
                        if !reaches_area(gun, seen, *size) {
                            continue;
                        }
                        let from = [place[0] - moved[0], place[1] - moved[1]];
                        if free_line(world, from, *centre, &[*sub, Some(s)]) {
                            cover += weight(gun) * volume / VOLUME_SHARE;
                            if eager {
                                cover *= BOARDING_COVER;
                            }
                        }
                    }
                }
                let danger = theirs
                    .iter()
                    .filter(|(g, place, _)| reaches_point(g, *place, p))
                    .map(|(g, place, _)| {
                        weight(g) * (1.0 - (distance(*place, p) / g.range).clamp(0.0, 0.9))
                    })
                    .sum();
                out.push(Position {
                    key: (s, i),
                    at: p,
                    cover: cover * value,
                    danger,
                });
            }
            if out.iter().any(|p| p.cover > 0.0) {
                out.retain(|p| p.cover > 0.0);
            }
        }
        out
    }

    /// How much an enemy submarine is worth.
    fn target_weight(&self, world: &World, sub: usize) -> f32 {
        let all = self.hostiles.len();
        let inside = self
            .hostiles
            .iter()
            .filter_map(|&c| items::entity_of(world, c))
            .filter(|&c| super::active(world, c) && conduct::sub_of(world, c) == Some(sub))
            .count();
        // Matches original behaviour: whole numbers are divided.
        if all > 0 && inside >= all {
            1.0
        } else {
            LEAST_WEIGHT
        }
    }
}

fn set_ram_timer(world: &mut World, helm: Entity, seconds: f32) {
    if let Some(mut s) = world.get_mut::<SteeringState>(helm) {
        s.ram_timer = seconds;
    }
}

fn go(world: &mut World, helm: Entity, to: [f32; 2]) {
    if let Some(mut s) = world.get_mut::<SteeringState>(helm) {
        s.set_tactical_destination(Some(to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn navigation(list: &[(f32, f32)]) -> Navigation {
        Navigation {
            state: State::Firing,
            patrol: Vec::new(),
            ram_cooldown: 0.0,
            close_enough: 0.0,
            may_patrol: true,
            enemies: vec![0],
            ram_countdown: 0.0,
            refresh: 60.0,
            force: FORCE_CHANGE,
            positions: list
                .iter()
                .enumerate()
                .map(|(i, &(cover, danger))| Position {
                    key: (0, i),
                    at: [i as f32 * 1000.0, 0.0],
                    cover,
                    danger,
                })
                .collect(),
            current: None,
            tried: Vec::new(),
        }
    }

    #[test]
    fn places_are_tried_one_after_the_other() {
        let mut n = navigation(&[(1.0, 1.0), (4.0, 1.0), (3.0, 1.0), (2.9, 1.0)]);
        let far = [0.0, 9000.0];
        let mut go = |here, dt| n.choose(here, dt).map(|p| p.key.1);
        assert_eq!(go(far, 4.0), Some(1), "the best one");
        assert_eq!(go(far, 4.0), Some(1), "still on the way");
        assert_eq!(go([1000.0, 0.0], 4.0), Some(2), "there: the next one");
        assert_eq!(go(far, 60.0), Some(3), "it takes too long");
        // More than half of them were tried: from the beginning.
        assert_eq!(go([3000.0, 0.0], 4.0), Some(1));
    }

    #[test]
    fn nothing_known_means_no_course() {
        assert!(navigation(&[]).choose([0.0; 2], 4.0).is_none());
        // No enemy gun near: infinitely good.
        let mut n = navigation(&[(1.0, 1.0), (1.0, 0.0)]);
        assert_eq!(n.choose([0.0; 2], 0.0).map(|p| p.key.1), Some(1));
    }
}
