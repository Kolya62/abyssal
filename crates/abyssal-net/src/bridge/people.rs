// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! People: the wire's character info and the simulation's.
//!
//! Rules: `docs/specs/net-entity-events.md` §12.

use abyssal_content::jobs::{CharacterInfo, InfoIdCounter, Team};
use abyssal_core::random::MtRandom;
use abyssal_formats::save::session as saved;
use abyssal_world::round::RoundContent;
use abyssal_world::round::crew::info_from_record;

use crate::character_events::{CharacterInfoState, JobState, SkillState};
use crate::codec::Int;

/// The number of a team on the wire.
#[must_use]
pub fn team_number(team: Team) -> u8 {
    match team {
        Team::None => 0,
        Team::Team1 => 1,
        Team::Team2 => 2,
        Team::FriendlyNpc => 3,
    }
}

/// The team of a number on the wire.
#[must_use]
pub fn team_of_number(team: u8) -> Team {
    match team {
        1 => Team::Team1,
        2 => Team::Team2,
        3 => Team::FriendlyNpc,
        _ => Team::None,
    }
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

fn opaque(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

fn index(i: i32) -> u8 {
    u8::try_from(i).unwrap_or(0)
}

/// Where a bot of a campaign's crew is, as character infos say it (`net-campaign.md` §7).
pub mod bot_status {
    /// To be hired into active service.
    pub const TO_ACTIVE: u8 = 0;
    /// To be hired onto the reserve bench.
    pub const TO_BENCH: u8 = 1;
    /// In active service. Everybody else has this too, players and people of the outposts.
    pub const ACTIVE: u8 = 2;
    /// On the reserve bench.
    pub const BENCH: u8 = 3;
}

/// An info as the clients hear of it.
#[must_use]
pub fn info_state(info: &CharacterInfo) -> CharacterInfoState {
    let head = info.head.as_ref();
    let choice = head.map(|h| &h.choice);
    let colors = |f: fn(&abyssal_content::characters::appearance::HeadChoice) -> [u8; 4]| {
        choice.map_or([255; 3], |c| rgb(f(c)))
    };
    CharacterInfoState {
        id: info.id,
        name: info.name.clone(),
        original_name: (info.original_name != info.name && !info.original_name.is_empty())
            .then(|| info.original_name.clone()),
        salary: info.salary,
        head_tags: head.map(|h| h.tags.clone()).unwrap_or_default(),
        attachments: head.map_or([0; 4], |h| h.list_indices.map(index)),
        colors: [
            colors(|c| c.skin_color),
            colors(|c| c.hair_color),
            colors(|c| c.facial_hair_color),
        ],
        job: info.job.as_ref().map(|j| {
            let mut skills: Vec<SkillState> = j
                .skills
                .iter()
                .map(|s| SkillState {
                    skill: s.identifier.clone(),
                    level: s.level,
                })
                .collect();
            skills.sort_by(|a, b| a.skill.cmp(&b.skill));
            JobState {
                job: j.prefab.numeric_id,
                variant: index(j.variant),
                skills,
            }
        }),
        bot_status: bot_status::ACTIVE,
        experience: info.experience,
        talent_points: Int(info.additional_talent_points.clamp(0, 100)),
        refund_points: Int(info.talents.refund_points.clamp(0, 100)),
        reset_count: Int(info.talents.reset_count.clamp(0, 100)),
        ..CharacterInfoState::default()
    }
}

/// The info behind what the server has told.
#[must_use]
pub fn info_of_state(
    content: &RoundContent,
    species: &str,
    state: &CharacterInfoState,
) -> CharacterInfo {
    let job = state.job.as_ref().and_then(|told| {
        let prefab = content
            .crew
            .jobs
            .jobs
            .iter()
            .find(|j| j.numeric_id == told.job);
        if prefab.is_none() {
            tracing::warn!("no job {:#x} for {}", told.job, state.name);
        }
        prefab.map(|p| (p, told))
    });
    let [skin, hair, facial] = state.colors.map(opaque);
    let record = saved::CharacterInfo {
        name: state.name.clone(),
        original_name: state
            .original_name
            .clone()
            .unwrap_or_else(|| state.name.clone()),
        species_name: species.to_owned(),
        salary: state.salary,
        experience_points: state.experience,
        additional_talent_points: state.talent_points.0,
        refund_points: state.refund_points.0,
        talent_reset_count: state.reset_count.0,
        start_items_given: true,
        head: Some(saved::Head {
            tags: state.head_tags.clone(),
            hair_index: i32::from(state.attachments[0]),
            beard_index: i32::from(state.attachments[1]),
            moustache_index: i32::from(state.attachments[2]),
            face_attachment_index: i32::from(state.attachments[3]),
            skin_color: skin,
            hair_color: hair,
            facial_hair_color: facial,
        }),
        job: job.map(|(prefab, told)| saved::Job {
            identifier: prefab.identifier.clone(),
            skills: told
                .skills
                .iter()
                .map(|s| saved::Skill {
                    identifier: s.skill.clone(),
                    level: s.level,
                    ..saved::Skill::default()
                })
                .collect(),
            ..saved::Job::default()
        }),
        ..saved::CharacterInfo::default()
    };
    // Everything is given, so the stream decides nothing.
    let mut stream = MtRandom::from_u32(u32::from(state.id));
    let mut issues = Vec::new();
    let mut info = info_from_record(
        &record,
        &content.characters,
        &content.crew,
        &mut InfoIdCounter::default(),
        &mut stream,
        &mut issues,
    );
    for issue in issues {
        tracing::debug!("{}: {issue}", state.name);
    }
    info.id = state.id;
    if let (Some(job), Some((_, told))) = (&mut info.job, job) {
        job.variant = i32::from(told.variant);
    }
    info
}
