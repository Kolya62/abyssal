// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's own death in a multiplayer round, as the game screen shows it: the line in the chat, and
//! in a campaign the question what to do now, its music, and the controls beside the line about
//! respawns.
//!
//! Rules: `docs/specs/net-campaign.md` §14.5.

use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::jobs::CharacterInfo;
use abyssal_core::readable_time::readable_time;
use abyssal_net::bridge::people::info_of_state;
use abyssal_net::server_settings::Setting;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::CauseOfDeathType;
use abyssal_sim::sim::crew::chat::ChatKind;
use abyssal_ui::hud::death::{
    ChoiceView, DeathAction, DeathHud, DeathQuestion, DeathView, SkillLoss,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_lobby::LobbyContent;
use abyssal_ui::{CursorKind, InputEvent, Rect, UiDrawList, UiResources, UiSound};
use abyssal_world::campaign::death::reduced;
use abyssal_world::round::{RoundContent, RoundView};

use super::services::Services;
use super::store::Texts;
use crate::play::online::link::Link;
use crate::play::online::{lobby_content, my_character, take_character};

/// The species of the players' characters.
const HUMAN: &str = "human";
// Matches original behaviour.
/// Seconds between a death and the question.
const QUESTION_AFTER: f32 = 1.0;
/// The music after one's own death, and its seconds.
pub const MUSIC: (&str, f32) = ("crewdead", 25.0);
/// Seconds between two looks at the bots.
const BOTS_INTERVAL: f32 = 0.5;

/// What the screen has to do.
#[derive(Debug, Default)]
pub struct DeathFrame {
    /// Sounds.
    pub sounds: Vec<UiSound>,
    /// The question has appeared: its music begins.
    pub asks: bool,
    /// The hiring window is wanted.
    pub hire: bool,
}

/// The player's death on the screen.
pub struct DeathScreen {
    hud: DeathHud,
    texts: Texts,
    /// What a new character is made of, once somebody wants one.
    lobby: Option<Arc<LobbyContent>>,
    /// The living character, and what it was like last.
    alive: Option<(EntityId, CharacterInfo)>,
    /// How the last one died.
    cause: Option<String>,
    /// The dead one.
    dead: Option<CharacterInfo>,
    /// Seconds until the question.
    asks_in: Option<f32>,
    /// How often the server has asked.
    asked: u32,
    /// The player has had a character in this round.
    has_played: bool,
    view: DeathView,
    looked: f32,
}

impl DeathScreen {
    /// For a round that begins.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let g = &settings.graphics;
        let res = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        Ok(Self {
            hud: DeathHud::new(res, size, content.new_game.art.clone())?,
            texts: Texts(content.texts.store(&language)),
            lobby: None,
            alive: None,
            cause: None,
            dead: None,
            asks_in: None,
            asked: 0,
            has_played: false,
            view: DeathView::default(),
            looked: 0.0,
        })
    }

    /// A window event; true if it belongs to the question alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.hud.event(ev, &self.texts)
    }

    /// Escape: closes a panel; false when there is none.
    pub fn escape(&mut self) -> bool {
        self.hud.escape()
    }

    /// The pointer is over it, or it has the whole mouse.
    pub fn mouse_on(&self) -> bool {
        self.hud.mouse_on()
    }

    /// Somebody types into it.
    pub fn has_text_focus(&self) -> bool {
        self.hud.has_text_focus()
    }

    /// The cursor over it.
    pub fn cursor_kind(&self) -> Option<CursorKind> {
        self.hud.mouse_on().then(|| self.hud.cursor_kind())
    }

    /// One frame. `all`: what a new character is made of; `place`: the room for the controls, right of
    /// the line about respawns; `shown`: the HUD is.
    pub fn frame(
        &mut self,
        link: &mut Link,
        view: &mut RoundView<'_>,
        (all, services): (&crate::play::Content, &mut Services),
        (place, shown): (Rect, bool),
        dt: f32,
    ) -> DeathFrame {
        let mut out = DeathFrame::default();
        let Some(content) = view.campaign.content.clone() else {
            return out;
        };
        self.watch(link, view);
        let campaign = view.session.is_some() && link.session.campaign().is_some();
        if !campaign || link.session.round().is_none() {
            // After the round there is nothing left to decide.
            self.asks_in = None;
            self.view.choice = None;
            self.hud.close();
        }
        if !campaign {
            return out;
        }
        if self.alive.is_some() {
            self.hud.close();
        } else if let Some(left) = &mut self.asks_in {
            *left -= dt;
            if *left <= 0.0 {
                self.asks_in = None;
                if !self.hud.is_open() {
                    let question = self.question(link, view, &content);
                    self.hud.ask(question, &self.texts);
                    out.asks = true;
                }
            }
        }
        self.look(link, view, services, (place, shown), dt);
        let cache = &mut self.lobby;
        let texts = &self.texts;
        let me = link.session.choices().clone();
        let mut lobby = || {
            let made = cache.get_or_insert_with(|| Arc::new(lobby_content(all, &texts.0)));
            (Arc::clone(made), my_character(&me))
        };
        for action in self.hud.frame(dt, &self.view, &mut lobby, texts) {
            match action {
                DeathAction::Wait => link.session.answer_after_death(true),
                DeathAction::Return => link.session.answer_after_death(false),
                DeathAction::Hire => out.hire = true,
                DeathAction::GoOnAs(id) => {
                    link.session.go_on_as(u16::try_from(id).unwrap_or_default());
                }
                DeathAction::NewCharacter(new) => {
                    let mut me = link.session.choices().clone();
                    take_character(&mut me, &new);
                    link.session.set_choices(me);
                    link.session.change_character();
                }
            }
        }
        out.sounds = self.hud.take_sounds();
        out
    }

    /// Notices the player's death, and that the server waits for an answer.
    fn watch(&mut self, link: &Link, view: &mut RoundView<'_>) {
        let Some(round) = link.session.round() else {
            return;
        };
        let living = round.own().filter(|c| view.sim.character_alive(*c));
        if let Some(own) = living {
            self.has_played = true;
            self.asks_in = None;
            self.dead = None;
            if let Some(info) = view.sim.character_info(own) {
                let same = { self.alive.as_ref() }
                    .is_some_and(|(id, known)| *id == own && known.job == info.job);
                if !same {
                    self.alive = Some((own, info.clone()));
                }
            }
        } else if let Some((own, info)) = self.alive.take()
            // Else the server has only taken control of them away.
            && !view.sim.character_alive(own)
        {
            self.cause = cause(view, own, &self.texts);
            self.dead = Some(info);
            self.asks_in = Some(QUESTION_AFTER);
            let how = self
                .cause
                .clone()
                .unwrap_or_else(|| self.texts.game("Self_CauseOfDeathDescription.Damage"));
            let line = format!("{how} {}", self.texts.game("DeathChatNotification"));
            view.sim.net_say(None, "", &line, ChatKind::Dead);
        }
        if round.questions() != self.asked {
            self.asked = round.questions();
            self.has_played = true;
            if living.is_none() && self.asks_in.is_none() {
                self.asks_in = Some(QUESTION_AFTER);
            }
        }
    }

    fn question(&self, link: &Link, view: &RoundView<'_>, content: &RoundContent) -> DeathQuestion {
        let settings = &link.session.lobby().settings;
        let percent = [
            Setting::SkillLossPercentageOnDeath,
            Setting::SkillLossPercentageOnImmediateRespawn,
        ]
        .map(|s| settings.number(s));
        let own = link.session.campaign().and_then(|c| c.own_character());
        let known = own.map(|state| info_of_state(content, HUMAN, state));
        let info = self.dead.as_ref().or(known.as_ref());
        let [permanent, ironman] = link.session.permadeath();
        DeathQuestion {
            cause: self.cause.clone(),
            permanent,
            ironman,
            lost: percent[0] as i32,
            may_return: settings.is(Setting::RespawnMode, "MidRound"),
            may_be_bot: settings.on(Setting::AllowBotTakeoverOnPermadeath),
            hiring: view.info.friendly_outpost,
            skills: info.map_or_else(Vec::new, |i| losses(i, content, percent, &self.texts)),
        }
    }

    /// What there is to choose from now.
    fn look(
        &mut self,
        link: &Link,
        view: &RoundView<'_>,
        services: &mut Services,
        (place, shown): (Rect, bool),
        dt: f32,
    ) {
        let round = link.session.round();
        let without = self.alive.is_none();
        let [permanent, ironman] = link.session.permadeath();
        let settings = &link.session.lobby().settings;
        let known = link.session.campaign().and_then(|c| c.own_character());
        // Nobody can choose anything while the shuttle is about to leave.
        let leaving = round.is_none_or(|r| r.shuttle_leaving());
        let may = if permanent {
            !ironman && known.is_none_or(|c| c.permanently_dead)
        } else {
            settings.is(Setting::RespawnMode, "MidRound") && (known.is_none() || self.has_played)
        };
        let percent = settings.number(Setting::SkillLossPercentageOnImmediateRespawn);
        self.view.choice = (shown && without && may && !leaving).then(|| ChoiceView {
            place,
            back: (!permanent).then(|| {
                let back = link.session.waits() == Some(false);
                (back, percent.round_ties_even() as i32)
            }),
            bots: permanent && settings.on(Setting::AllowBotTakeoverOnPermadeath),
            hire: permanent && view.info.friendly_outpost,
        });
        self.view.ends = round.and_then(|r| r.ends_in()).map(|left| {
            let time = readable_time(&|key| self.texts.game(key), left);
            self.texts.game("endinground").replace("[time]", &time)
        });
        self.looked += dt;
        if permanent && without && self.looked >= BOTS_INTERVAL {
            self.looked = 0.0;
            let bots = services.bots_to_be(view);
            if *self.view.bots != bots {
                self.view.bots = Arc::new(bots);
            }
        }
    }

    /// Draws it.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hud.draw(list);
    }
}

/// How somebody has died, in words meant for them. `None`: nobody knows.
fn cause(view: &RoundView<'_>, who: EntityId, texts: &Texts) -> Option<String> {
    let health = view.sim.character_health(who)?;
    let cause = health.cause_of_death.as_ref()?;
    let affliction = { cause.affliction }
        .zip(view.sim.affliction_prefabs())
        .and_then(|(a, all)| all.prefabs.get(a));
    if let Some(text) = affliction.and_then(|a| a.own_death_text(&|k| texts.game_opt(k))) {
        return Some(text);
    }
    let kind = match cause.kind {
        CauseOfDeathType::Unknown => return None,
        CauseOfDeathType::Pressure => "Pressure",
        CauseOfDeathType::Suffocation => "Suffocation",
        CauseOfDeathType::Drowning => "Drowning",
        CauseOfDeathType::Affliction | CauseOfDeathType::Disconnected => "Damage",
    };
    Some(texts.game(&format!("Self_CauseOfDeathDescription.{kind}")))
}

/// What death takes of the skills, and coming back at once. Without what talents keep: only the server
/// knows that.
fn losses(
    info: &CharacterInfo,
    content: &RoundContent,
    percent: [f32; 2],
    texts: &Texts,
) -> Vec<SkillLoss> {
    let Some(job) = &info.job else {
        return Vec::new();
    };
    let hidden = |id: &str| content.crew.skill_settings.is_outpost_skill(id);
    let mut skills: Vec<_> = { job.skills.iter() }
        .filter(|s| !hidden(&s.identifier))
        .collect();
    skills.sort_by(|a, b| b.level.total_cmp(&a.level));
    skills
        .into_iter()
        .map(|s| {
            let less = |level: f32, percent: f32| {
                reduced(&job.prefab.skills, &s.identifier, level, percent) as i32
            };
            let before = s.level as i32;
            let after = less(s.level, percent[0]);
            let at_once = less(after as f32, percent[1]);
            SkillLoss {
                name: texts.game(&format!("SkillName.{}", s.identifier)),
                tip: texts.game_opt(&format!("SkillDescription.{}", s.identifier)),
                left: [after, at_once].map(|v| (v, v - before)),
            }
        })
        .collect()
}
