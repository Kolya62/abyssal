// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! People under escort who lose their mind: psychosis makes them afraid,
//! desperate or berserk, and they turn on others.
//!
//! Rules: docs/specs/ai-human.md §17.1.

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Component, Entity, World};

use super::controller::Controller;
use super::nav::rand;
use super::objectives::combat::{Abort, Mode};
use super::reactions::{CombatOptions, add_combat_with};
use super::{Line, conduct, items};
use crate::sim::characters::Character;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::info::team_of;
use crate::sim::missions::{add_team_change, remove_team_change};
use crate::sim::{EntityOrder, STEP, TickCount};

// Matches original behaviour: `ai-human.md` §17.1.
const INTERVAL: f32 = 7.5;
const TEAM_CHANGE: &str = "mental";

/// How someone feels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Mood {
    /// Nothing wrong.
    #[default]
    Normal,
    /// Talks nonsense.
    Confused,
    /// Flees from others.
    Afraid,
    /// Defends itself against nobody.
    Desperate,
    /// Attacks everybody.
    Berserk,
}

impl Mood {
    /// From psychosis as a share of its maximum, times the chance factor.
    fn of(share: f32) -> Self {
        match (share * 5.0) as i32 {
            ..=0 => Self::Normal,
            1 => Self::Confused,
            2 => Self::Afraid,
            3 => Self::Desperate,
            _ => Self::Berserk,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Confused => "Confused",
            Self::Afraid => "Afraid",
            Self::Desperate => "Desperate",
            Self::Berserk => "Berserk",
        }
    }
}

/// The state of mind of an escorted character.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Mind {
    /// How it feels.
    pub mood: Mood,
    /// Seconds to the next look at it.
    timer: f32,
    /// When it lets go of whom it attacked (s).
    calm_at: f64,
}

fn now(world: &World) -> f64 {
    world.resource::<TickCount>().0 as f64 * STEP
}

/// Afraid, desperate or berserk: what it does is no accident.
pub fn unstable(world: &World, e: Entity) -> bool {
    world.get::<Mind>(e).is_some_and(|m| m.mood >= Mood::Afraid)
}

/// The fit that made it attack somebody is over.
pub(super) fn calm(world: &World, e: Entity) -> bool {
    world.get::<Mind>(e).is_none_or(|m| now(world) >= m.calm_at)
}

/// Psychosis as a share of its greatest strength.
fn psychosis(world: &World, e: Entity) -> f32 {
    let share = || {
        let library = &world.get_resource::<AfflictionRegistry>()?.0;
        let max = library.get("psychosis")?.max_strength;
        let healths = world.get_resource::<Healths>()?;
        let health = healths.0.get(&items::id_of(world, e)?)?;
        Some(health.strength_of(library, Some("psychosis"), true) / max.max(1.0))
    };
    share().unwrap_or(0.0)
}

/// One tick of an escorted bot's mind.
pub(super) fn update(world: &mut World, e: Entity, c: &mut Controller) {
    let Some(mut mind) = world.get::<Mind>(e).copied() else {
        return;
    };
    mind.timer -= STEP as f32;
    if mind.timer <= 0.0 {
        let share = psychosis(world, e);
        let mut mood = if share > 0.0 {
            Mood::of(share * rand(world, 1.0, 1.2))
        } else {
            Mood::Normal
        };
        let mut attacked = false;
        if mood <= Mood::Confused {
            mind.calm_at = 0.0;
        } else {
            // Berserk stays until the head clears.
            if mind.mood == Mood::Berserk {
                mood = Mood::Berserk;
            }
            // Others get an interval to notice what is coming.
            if mood == mind.mood {
                attacked = attack(world, e, c, mood);
                if attacked {
                    mind.calm_at = now(world) + f64::from(INTERVAL);
                }
            }
        }
        if !attacked && mood != Mood::Normal {
            say(world, e, &format!("dialogmentalstate{}", mood.name()), 35.0);
        }
        if mood != Mood::Berserk {
            remove_team_change(world, e, TEAM_CHANGE);
        }
        mind.mood = mood;
        mind.timer = INTERVAL * rand(world, 0.75, 1.25);
    }
    world.entity_mut(e).insert(mind);
}

fn say(world: &mut World, e: Entity, line: &str, interval: f32) {
    let delay = rand(world, 0.5, 1.0);
    if let Some(id) = items::id_of(world, e) {
        let line = Line {
            identifier: line,
            key: line,
            fallback: None,
            args: &[],
            delay,
            interval,
        };
        super::say_line(world, id, &line, None);
    }
}

/// Turns on somebody it sees. False when nobody is there.
fn attack(world: &mut World, e: Entity, c: &mut Controller, mood: Mood) -> bool {
    let team = team_of(world, e);
    let seen: Vec<Entity> = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&t| {
            t != e
                && (mood == Mood::Berserk || team_of(world, t) != team)
                && world.get::<Character>(t).is_some_and(|ch| {
                    ch.alive
                        && ch.enabled
                        && !ch.removed
                        && !ch.incapacitated
                        && ch.hull.is_some_and(|h| c.brain.visible.contains(&h))
                })
        })
        .collect();
    if seen.is_empty() {
        return false;
    }
    let pick = (rand(world, 0.0, 1.0) * seen.len() as f32) as usize;
    let target = seen[pick.min(seen.len() - 1)];
    let guard = conduct::is_security(world, e);
    let human = world.get::<Character>(target).is_some_and(|t| t.humanoid);
    let (mode, name) = match mood {
        Mood::Afraid if guard => (Mode::Arrest, "Arrest"),
        Mood::Afraid => (Mode::Retreat, "Retreat"),
        Mood::Desperate if guard && human => (Mode::Arrest, "Arrest"),
        Mood::Desperate => (Mode::Defensive, "Defensive"),
        _ => (Mode::Offensive, "Offensive"),
    };
    let options = CombatOptions {
        abort: Abort::Calm,
        allow_hold_fire: guard && mood == Mood::Afraid,
        ..CombatOptions::default()
    };
    add_combat_with(world, e, c, target, mode, options);
    say(world, e, &format!("dialogmentalstatereaction{name}"), 25.0);
    if mood == Mood::Berserk {
        add_team_change(world, e, TEAM_CHANGE, Team::None);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::Mood;

    #[test]
    fn moods_by_strength() {
        let of = |strength: f32, chance: f32| Mood::of(strength / 100.0 * chance);
        assert_eq!(of(0.0, 1.2), Mood::Normal);
        assert_eq!(of(19.0, 1.0), Mood::Normal);
        assert_eq!(of(19.0, 1.2), Mood::Confused);
        assert_eq!(of(45.0, 1.0), Mood::Afraid);
        assert_eq!(of(61.0, 1.0), Mood::Desperate);
        assert_eq!(of(100.0, 1.2), Mood::Berserk);
    }
}
