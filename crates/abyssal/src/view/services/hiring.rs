// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hiring window's side of the game screen: what it shows of the
//! campaign, and carrying out what the player asks for.
//!
//! Rules: `docs/specs/campaign-ui/02-crew-hiring.md`.

use abyssal_content::jobs::CharacterInfo;
use abyssal_ui::screens::crew_hiring::{
    HiringAction, HiringModel, HiringScreen, List, Person, Replacing, SkillLine,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, UiSound};
use abyssal_world::campaign::reputation;
use abyssal_world::campaign::round_state::CampaignRole;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::hiring::{self, Hired, Named};

use super::Shared;

/// The hiring window and what it shows.
pub struct HiringView {
    pub(super) screen: HiringScreen,
    pub(super) model: HiringModel,
    /// Every faction's reputation as seen last.
    reputations: Vec<f32>,
    /// What the server had said last, on a client.
    heard: u64,
    /// It was opened from elsewhere than the desk, to find somebody to go on
    /// as after permanent death (`net-campaign.md` §7.4).
    pub(super) from_afar: bool,
}

impl HiringView {
    pub(super) fn new(screen: HiringScreen) -> Self {
        Self {
            screen,
            model: HiringModel::default(),
            reputations: Vec::new(),
            heard: 0,
            from_afar: false,
        }
    }

    /// Shows the window at the current location.
    pub(super) fn open(&mut self, view: &mut RoundView<'_>, sh: &mut Shared) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        hiring::prepare(view, &content);
        self.from_afar = false;
        self.read(view, &content, sh);
        self.screen.open();
    }

    /// One frame. Reputation is watched while the window is closed too.
    pub(super) fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        sh: &mut Shared,
    ) -> Vec<UiSound> {
        let Some(content) = view.campaign.content.clone() else {
            return Vec::new();
        };
        let now: Vec<f32> = view
            .session
            .as_deref()
            .and_then(|s| s.campaign())
            .map(|c| {
                let factions = &content.map.factions;
                factions.iter().map(|f| reputation::value(c, f)).collect()
            })
            .unwrap_or_default();
        if now != self.reputations {
            if !self.reputations.is_empty() {
                self.model.reputation_changes += 1;
                self.model.revision += 1;
            }
            self.reputations = now;
        }
        if !self.screen.is_open() {
            return Vec::new();
        }
        let session = view.session.as_deref();
        let heard = session.map_or(0, |s| s.services.hiring.revision());
        if self.model.balance != abyssal_world::services::balance(view)
            || self.model.crew_size != hiring::crew_size(view)
            || self.model.looks_on == view.campaign.rights.hire
            || self.model.replacing != replacing(view)
            || self.heard != heard
        {
            self.heard = heard;
            self.read(view, &content, sh);
        }
        let (actions, sounds) = self.screen.update(dt, &self.model, &sh.texts);
        let acted = actions.iter().any(|a| *a != HiringAction::Closed);
        for a in actions {
            match a {
                HiringAction::Add(id) => {
                    hiring::add_pending(view, id as u16, false);
                }
                HiringAction::AddToBench(id) => {
                    hiring::add_pending(view, id as u16, true);
                }
                HiringAction::Bench(id) => {
                    hiring::bench::toggle(view, id as u16);
                }
                HiringAction::TakeOver(id) => {
                    hiring::replace::wish(view, id as u16);
                    self.screen.close();
                }
                HiringAction::Remove(id) => hiring::remove_pending(view, id as u16),
                HiringAction::Clear => hiring::clear_pending(view),
                HiringAction::Validate => {
                    // The money message with its sound is the campaign HUD's.
                    let hired = hiring::validate(view, &content);
                    if hired.count() > 0 {
                        let news = news_of(view, hired);
                        self.screen.hired(&self.model.location, &news, &sh.texts);
                        hiring::prepare(view, &content);
                    }
                }
                HiringAction::Fire(id) => {
                    hiring::fire(view, id as u16);
                }
                HiringAction::Rename(list, id, name) => {
                    let who = match list {
                        List::Crew => Named::Crew(id as u16),
                        _ => Named::Pending(id as u16),
                    };
                    hiring::rename(view, who, &name);
                }
                HiringAction::Closed => {}
            }
        }
        if acted {
            self.read(view, &content, sh);
        }
        sounds
    }

    /// Reads the campaign for the window.
    fn read(&mut self, view: &RoundView<'_>, content: &RoundContent, sh: &mut Shared) {
        let controlled = view.sim.controlled();
        let offer = hiring::offer(view);
        let mut candidates = Vec::new();
        let mut pending = Vec::new();
        for c in offer.map_or(&[][..], |o| &o.available) {
            let mut p = person(usize::from(c.info.id), &c.info, content, sh);
            p.price = match view.campaign.replacing {
                Some(how) => hiring::replace::price(view, &c.info, how.percent),
                None => hiring::price(view, &c.info),
            };
            p.title.clone_from(&c.title);
            p.trusted = hiring::enough_reputation(view, content, c);
            if let Some((faction, least)) = &c.requirement {
                let t = &sh.texts;
                p.faction_color = content.map.faction(faction).map(|f| rgba(f.icon_color));
                p.requirement = Some(
                    t.game("campaignstore.reputationrequired")
                        .replace("[amount]", &(*least as i32).to_string())
                        .replace("[faction]", &t.game(&format!("faction.{faction}"))),
                );
            }
            if let Some(how) = offer.and_then(|o| o.pending(c.info.id)) {
                p.bench = how.bench;
                pending.push(p);
            } else {
                candidates.push(p);
            }
        }
        let crew = hiring::members(view, content)
            .iter()
            .filter(|m| m.character.is_none() || m.character != controlled)
            .map(|m| {
                let mut p = person(usize::from(m.info.id), &m.info, content, sh);
                p.bench = m.bench;
                p
            })
            .collect();
        let offered = offer.is_some_and(|o| !o.available.is_empty());
        self.model = HiringModel {
            revision: self.model.revision + 1,
            reputation_changes: self.model.reputation_changes,
            balance: abyssal_world::services::balance(view),
            funds: super::funds(view),
            candidates: offered.then_some(candidates),
            pending,
            crew,
            crew_size: hiring::crew_size(view),
            crew_max: hiring::MAX_CREW,
            total: hiring::total(view),
            location: super::location_name(view),
            mouse_label: sh.texts.game("Input.LeftMouse"),
            benches: view.campaign.role != CampaignRole::Alone,
            looks_on: !view.campaign.rights.hire,
            replacing: replacing(view),
        };
    }
}

/// The player looks for somebody to go on as.
fn replacing(view: &RoundView<'_>) -> Option<Replacing> {
    let allowed = |how: abyssal_world::campaign::round_state::Replacing| how.allowed;
    let how = view.campaign.replacing.map(allowed);
    how.map(|allowed| Replacing { allowed })
}

/// The bots a player can go on as: on the bench, alive in the round, or hired and not here yet.
pub(super) fn bots_to_be(
    view: &RoundView<'_>,
    content: &RoundContent,
    sh: &mut Shared,
) -> Vec<Person> {
    let players = &view.campaign.player_characters;
    // Whoever has no body is on the bench or just hired.
    let free = |c: abyssal_sim::EntityId| !players.contains(&c) && view.sim.character_alive(c);
    let members = hiring::members(view, content).into_iter();
    { members.filter(|m| m.character.is_none_or(free)) }
        .map(|m| Person {
            bench: m.bench,
            ..person(usize::from(m.info.id), &m.info, content, sh)
        })
        .collect()
}

/// The texts about new members (`net-campaign.md` §7.3.1).
fn news_of(view: &RoundView<'_>, hired: Hired) -> Vec<&'static str> {
    let mut texts = Vec::new();
    if hired.active > 0 {
        texts.push("crewhiredmessage");
    }
    if hired.bench > 0 {
        texts.push(if view.campaign.dead_become_bots {
            "crewhiredmessage.reservebench.permadeath"
        } else {
            "crewhiredmessage.reservebench"
        });
    }
    texts
}

pub(super) fn rgba(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

/// The job whose icon stands for a skill (`character-info.md` §4.3).
pub(super) fn icon_job(skill: &str) -> Option<&'static str> {
    [
        ("electrical", "engineer"),
        ("helm", "captain"),
        ("mechanical", "mechanic"),
        ("medical", "medicaldoctor"),
        ("weapons", "securityofficer"),
    ]
    .iter()
    .find(|(s, _)| s.eq_ignore_ascii_case(skill))
    .map(|(_, j)| *j)
}

/// What a row and its preview show of a character.
pub(super) fn person(
    id: usize,
    info: &CharacterInfo,
    content: &RoundContent,
    sh: &mut Shared,
) -> Person {
    let job = info.job.as_ref();
    let mut skills: Vec<_> = job.map(|j| j.skills.clone()).unwrap_or_default();
    skills.sort_by(|a, b| b.level.total_cmp(&a.level));
    let primary = job
        .and_then(|j| j.prefab.primary_skill())
        .and_then(|p| {
            skills
                .iter()
                .find(|s| s.identifier.eq_ignore_ascii_case(&p.identifier))
        })
        .or(skills.first());
    let job_color = job.map(|j| rgba(j.prefab.ui_color));
    let color = job_color.or(Some(Color::WHITE));
    let skill_icon = primary.and_then(|s| sh.skill_icon(content, &s.identifier, color));
    let t = &sh.texts;
    let category = sh.art.as_ref().and_then(|a| {
        let (_, tags) = a
            .looks
            .vars
            .iter()
            .find(|(v, _)| v.eq_ignore_ascii_case(&a.menu_var))?;
        let tag = info.head_tags().iter().find(|t| tags.contains(t))?;
        Some((t.game(&a.menu_var), t.game(tag)))
    });
    let personality = info
        .personality
        .as_ref()
        .and_then(|p| content.crew.traits.get(p))
        .map(|p| p.display_name(&|k| t.game_opt(k)));
    Person {
        id,
        name: info.name.clone(),
        original_name: info.original_name.clone(),
        job: job.map_or_else(String::new, |j| {
            t.game(&format!("JobName.{}", j.identifier()))
        }),
        job_color,
        trusted: true,
        skill: primary.map(|s| s.level),
        skill_icon,
        salary: info.salary,
        price: info.salary,
        head: info.head.as_ref().map(|h| h.choice),
        category,
        personality,
        skills: skills
            .iter()
            .map(|s| SkillLine {
                name: t.game(&format!("SkillName.{}", s.identifier)),
                description: t
                    .game_opt(&format!("SkillDescription.{}", s.identifier))
                    .unwrap_or_default(),
                level: s.level,
            })
            .collect(),
        ..Person::default()
    }
}
