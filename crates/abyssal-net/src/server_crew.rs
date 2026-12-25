// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who gets which job when a multiplayer round starts, and the crew that comes of it.
//!
//! Rules: `docs/specs/net-round-start.md` §8.

use std::sync::Arc;

use abyssal_content::jobs::info::{CharacterInfo, Job};
use abyssal_content::jobs::{JobPrefab, JobPrefabs, Team};
use abyssal_core::random::{GameRng, range_i32, shuffle};
use abyssal_sim::Simulation;
use abyssal_sim::sim::info::{Arrival, Muster, SpawnPoint};
use abyssal_world::round::RoundContent;

use crate::bridge::people::info_of_state;
use crate::character_events::{CharacterInfoState, JobState};
use crate::round_messages::{JobPreference, NetCharacterInfo};

/// The species of the crew.
const HUMAN: &str = "human";
/// How many of a player's preferences count.
const PREFERENCES: usize = 3;

/// A player who gets a character.
#[derive(Debug, Clone, Default)]
pub struct Player {
    /// The name.
    pub name: String,
    /// The team, where there are two.
    pub team: Team,
    /// The looks and the preferred jobs, if the player has sent any.
    pub character: Option<NetCharacterInfo>,
    /// The karma (0–100).
    pub karma: f32,
    /// The character they have in the campaign.
    pub kept: Option<Box<CharacterInfo>>,
    /// They come back with the next round, not during this one.
    pub waits: bool,
    /// They come aboard the submarine, whatever brings the others.
    pub aboard: bool,
}

impl Player {
    fn preferences(&self) -> &[JobPreference] {
        self.character.as_ref().map_or(&[], |c| c.jobs.as_slice())
    }
}

/// A job and one of its variants.
pub type Assigned = (Arc<JobPrefab>, i32);

/// Gives every player a job: jobs that are always allowed, then the ones the crew must have, then
/// the preferences, then what is left. `taken` are the jobs of living characters.
#[must_use]
pub fn assign_jobs(
    jobs: &JobPrefabs,
    players: &[Player],
    taken: &[String],
    rng: &mut impl GameRng,
) -> Vec<Assigned> {
    let list = &jobs.jobs;
    let index = |id: &str| {
        list.iter()
            .position(|j| j.identifier.eq_ignore_ascii_case(id))
    };
    // Per player: the wanted jobs that exist.
    let wanted: Vec<Vec<(usize, i32)>> = players
        .iter()
        .map(|p| {
            p.preferences()
                .iter()
                .filter_map(|j| Some((index(&j.job)?, i32::from(j.variant))))
                .collect()
        })
        .collect();
    let mut count = vec![0i32; list.len()];
    for i in taken.iter().filter_map(|t| index(t)) {
        count[i] += 1;
    }
    let mut result: Vec<Option<(usize, i32)>> = vec![None; players.len()];
    let mut open: Vec<usize> = (0..players.len()).collect();
    shuffle(rng, &mut open);

    open.retain(|&p| match wanted[p].first() {
        Some(&(job, variant)) if list[job].allow_always => {
            result[p] = Some((job, variant));
            false
        }
        _ => true,
    });

    let variant_of = |p: usize, job: usize, rng: &mut dyn FnMut(i32) -> i32| {
        wanted[p].iter().find(|w| w.0 == job).map_or_else(
            || rng(i32::try_from(list[job].variant_count()).unwrap_or(1).max(1)),
            |w| w.1,
        )
    };
    // The jobs a crew must have: first to those who want them, then to anybody.
    let mut missing = true;
    while missing && !open.is_empty() {
        missing = false;
        for force in [false, true] {
            for job in 0..list.len() {
                if open.is_empty() || count[job] >= list[job].min_number {
                    continue;
                }
                let best = open
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| players[**p].karma >= list[job].min_karma)
                    .filter_map(|(k, p)| Some((wanted[*p].iter().position(|w| w.0 == job)?, k)))
                    .min();
                let k = match best {
                    Some((_, k)) => k,
                    None if force => pick(rng, open.len()),
                    None => continue,
                };
                let p = open.remove(k);
                let variant = variant_of(p, job, &mut |n| range_i32(rng, 0, n));
                result[p] = Some((job, variant));
                count[job] += 1;
                missing |= count[job] < list[job].min_number;
            }
        }
    }

    for rank in 0..PREFERENCES {
        for k in (0..open.len()).rev() {
            let p = open[k];
            let Some(&(job, variant)) = wanted[p].get(rank) else {
                continue;
            };
            if count[job] < list[job].max_number && players[p].karma >= list[job].min_karma {
                result[p] = Some((job, variant));
                count[job] += 1;
                open.remove(k);
            }
        }
    }

    for p in open {
        let free: Vec<usize> = (0..list.len())
            .filter(|&j| {
                !list[j].hidden
                    && count[j] < list[j].max_number
                    && players[p].karma >= list[j].min_karma
            })
            .collect();
        let any: Vec<usize> = (0..list.len()).filter(|&j| !list[j].hidden).collect();
        let from = if free.is_empty() { &any } else { &free };
        if from.is_empty() {
            continue;
        }
        let wish = wanted[p].iter().find(|w| from.contains(&w.0)).copied();
        let choice = wish.unwrap_or_else(|| (from[pick(rng, from.len())], 0));
        count[choice.0] += 1;
        result[p] = Some(choice);
    }
    result
        .into_iter()
        .filter_map(|r| r.map(|(job, variant)| (Arc::clone(&list[job]), variant)))
        .collect()
}

/// Jobs for `bots` more crew members beside the `crew`: what the crew lacks first, then mostly what
/// it has the least of.
#[must_use]
pub fn assign_bot_jobs(
    jobs: &JobPrefabs,
    crew: &[Assigned],
    bots: usize,
    rng: &mut impl GameRng,
) -> Vec<Assigned> {
    let list: Vec<&Arc<JobPrefab>> = jobs.jobs.iter().filter(|j| !j.hidden).collect();
    if list.is_empty() {
        return Vec::new();
    }
    let mut count: Vec<i32> = list
        .iter()
        .map(|j| {
            let same = crew.iter().filter(|c| c.0.identifier == j.identifier);
            i32::try_from(same.count()).unwrap_or(i32::MAX)
        })
        .collect();
    (0..bots)
        .map(|_| {
            let below = |limit: &dyn Fn(&JobPrefab) -> i32| -> Vec<usize> {
                (0..list.len())
                    .filter(|&j| count[j] < limit(list[j]))
                    .collect()
            };
            let needed = below(&|j| j.min_number);
            let usual = below(&|j| j.initial_count);
            let free = below(&|j| j.max_number);
            let job = if !needed.is_empty() {
                needed[pick(rng, needed.len())]
            } else if !usual.is_empty() {
                usual[pick(rng, usual.len())]
            } else if !free.is_empty() {
                let weight = |j: usize| 1.0 / f64::from(count[j]).max(0.01);
                let total: f64 = free.iter().map(|&j| weight(j)).sum();
                let mut left = rng.next_double() * total;
                *free
                    .iter()
                    .find(|&&j| {
                        left -= weight(j);
                        left <= 0.0
                    })
                    .unwrap_or(&free[0])
            } else {
                pick(rng, list.len())
            };
            count[job] += 1;
            let variants = i32::try_from(list[job].variant_count()).unwrap_or(1).max(1);
            (Arc::clone(list[job]), range_i32(rng, 0, variants))
        })
        .collect()
}

fn pick(rng: &mut impl GameRng, len: usize) -> usize {
    let n = i32::try_from(len).unwrap_or(i32::MAX);
    usize::try_from(range_i32(rng, 0, n))
        .unwrap_or(0)
        .min(len.saturating_sub(1))
}

/// Where a crew appears.
#[derive(Debug, Clone, Copy)]
pub struct Berth<'a> {
    /// Whose crew they are.
    pub team: Team,
    /// The submarine they belong to, if they have one.
    pub home: Option<usize>,
    /// The one they appear in: the same, the shuttle that brings them back, or the outpost they
    /// live in.
    pub sub: usize,
    /// They begin at these places instead, if there are any (in an outpost).
    pub points: &'a [SpawnPoint],
}

/// The crew of a round: the players' characters in their order, then the bots, `None` where one
/// could not be made. `taken`: the jobs of those who are alive already.
pub fn spawn_crew(
    sim: &mut Simulation,
    content: &RoundContent,
    berth: Berth<'_>,
    taken: &[String],
    players: &[Player],
    bots: usize,
    rng: &mut impl GameRng,
) -> Vec<Option<Arrival>> {
    let jobs = &content.crew.jobs;
    // Whoever has a character in the campaign keeps its job.
    let kept = |p: &Player| Some(p.kept.as_ref()?.job.as_ref()?.identifier().to_owned());
    let taken: Vec<String> = { taken.iter().cloned() }
        .chain(players.iter().filter_map(kept))
        .collect();
    let new: Vec<Player> = { players.iter().filter(|p| p.kept.is_none()) }
        .cloned()
        .collect();
    let assigned = assign_jobs(jobs, &new, &taken, rng);
    let there = taken
        .iter()
        .filter_map(|t| jobs.get(t))
        .map(|j| (Arc::clone(j), 0));
    let crew: Vec<Assigned> = assigned.iter().cloned().chain(there).collect();
    let bot_jobs = assign_bot_jobs(jobs, &crew, bots, rng);
    let mut assigned = assigned.into_iter();
    let mut infos: Vec<CharacterInfo> = { players.iter() }
        .filter_map(|player| match &player.kept {
            Some(info) => Some((**info).clone()),
            // Everybody else has got a job.
            None => Some(player_info(sim, content, player, assigned.next()?, rng)),
        })
        .collect();
    let made = infos.len();
    infos.extend(
        bot_jobs
            .into_iter()
            .map(|job| sim.create_info(&content.characters, HUMAN, Some(job), "")),
    );
    let Berth {
        team,
        home,
        sub,
        points,
    } = berth;
    // Teams in an outpost each have places of their own for every job.
    let drawn = if sim.duel().is_some() {
        sim.draw_places(&infos, points)
    } else {
        points.to_vec()
    };
    let muster = Muster {
        team,
        home,
        sub,
        places: &drawn,
    };
    let crew = sim.muster(&content.characters, infos, &muster);
    for bot in crew.iter().skip(made).flatten() {
        sim.add_to_crew(bot.id);
    }
    crew
}

/// The person a player has put together, in the job they got.
pub fn player_info(
    sim: &mut Simulation,
    content: &RoundContent,
    player: &Player,
    (job, variant): Assigned,
    rng: &mut impl GameRng,
) -> CharacterInfo {
    // Rolls what the player has not chosen, and gives the info its number.
    let rolled = sim.create_info(
        &content.characters,
        HUMAN,
        Some((Arc::clone(&job), variant)),
        &player.name,
    );
    let Some(looks) = player
        .character
        .as_ref()
        .filter(|c| !c.head_tags.is_empty())
    else {
        return rolled;
    };
    let known = content
        .characters
        .get(HUMAN)
        .and_then(|p| Looks::read(&p.element));
    let color = |wish: [u8; 3], list: ColorsOf| {
        let Some(known) = known.as_ref().map(list) else {
            return wish;
        };
        let same = |c: &[u8; 4]| c[..3] == wish;
        match (known.iter().any(|(c, _)| same(c)), known.first()) {
            (false, Some((c, _))) => {
                tracing::debug!("{} wants a color that does not exist", player.name);
                [c[0], c[1], c[2]]
            }
            _ => wish,
        }
    };
    let state = CharacterInfoState {
        id: rolled.id,
        name: player.name.clone(),
        salary: rolled.salary,
        head_tags: looks.head_tags.clone(),
        attachments: [
            looks.hair,
            looks.beard,
            looks.moustache,
            looks.face_attachment,
        ],
        colors: [
            color(looks.skin_color, |l| &l.skin_colors),
            color(looks.hair_color, |l| &l.hair_colors),
            color(looks.facial_hair_color, |l| &l.facial_hair_colors),
        ],
        job: Some(JobState {
            job: job.numeric_id,
            variant: u8::try_from(variant).unwrap_or(0),
            skills: Vec::new(),
        }),
        ..CharacterInfoState::default()
    };
    let mut info = info_of_state(content, HUMAN, &state);
    let duel = sim.duel().is_some();
    info.job = Some(Job::roll(job, variant, duel, rng));
    info.personality = rolled.personality;
    info.start_items_given = false;
    info
}

type Looks = abyssal_content::characters::appearance::HeadLooks;

/// One of the color lists of the known looks, each color with its weight.
type ColorsOf = fn(&Looks) -> &[([u8; 4], f32)];

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;

    fn job(id: &str, min: i32, max: i32) -> Arc<JobPrefab> {
        let mut j = JobPrefab::new(id);
        (j.min_number, j.max_number, j.initial_count) = (min, max, 1);
        Arc::new(j)
    }

    fn jobs() -> JobPrefabs {
        JobPrefabs {
            jobs: vec![
                job("captain", 1, 1),
                job("mechanic", 0, 2),
                job("engineer", 0, 1),
            ],
            ..JobPrefabs::default()
        }
    }

    fn player(name: &str, wants: &[&str]) -> Player {
        Player {
            name: name.to_owned(),
            karma: 100.0,
            character: Some(NetCharacterInfo {
                jobs: wants
                    .iter()
                    .map(|j| JobPreference {
                        job: (*j).to_owned(),
                        variant: 0,
                    })
                    .collect(),
                ..NetCharacterInfo::default()
            }),
            ..Player::default()
        }
    }

    fn names(assigned: &[Assigned]) -> Vec<&str> {
        assigned.iter().map(|a| a.0.identifier.as_str()).collect()
    }

    #[test]
    fn the_crew_gets_what_it_must_have_and_what_the_players_want() {
        let mut rng = MtRandom::from_u32(1);
        // Alone, somebody must be the captain, wanted or not.
        let one = assign_jobs(&jobs(), &[player("a", &["mechanic"])], &[], &mut rng);
        assert_eq!(names(&one), ["captain"]);
        // The one who wants it is asked first.
        let crew = [
            player("a", &["mechanic"]),
            player("b", &["engineer", "captain"]),
            player("c", &["mechanic"]),
        ];
        for seed in 0..20 {
            let mut rng = MtRandom::from_u32(seed);
            let got = assign_jobs(&jobs(), &crew, &[], &mut rng);
            assert_eq!(names(&got), ["mechanic", "captain", "mechanic"]);
        }
        // Somebody has it already.
        let taken = ["captain".to_owned()];
        let got = assign_jobs(&jobs(), &crew, &taken, &mut rng);
        assert_eq!(names(&got), ["mechanic", "engineer", "mechanic"]);
    }

    #[test]
    fn bots_fill_the_gaps() {
        let mut rng = MtRandom::from_u32(3);
        let crew = vec![(job("mechanic", 0, 2), 0)];
        let bots = assign_bot_jobs(&jobs(), &crew, 3, &mut rng);
        let mut got = names(&bots);
        assert_eq!(got[0], "captain");
        assert_eq!(got[1], "engineer");
        assert_eq!(got[2], "mechanic");
        got.sort_unstable();
        assert_eq!(got.len(), 3);
    }
}
