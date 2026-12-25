// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The summary screen between campaign rounds and the game-over summary:
//! the round summary built from the flow's summary record, the waiting
//! text while the next round builds, and the buttons' commands.
//!
//! Rules: `docs/specs/round-flow.md` §11–§13, `docs/specs/campaign-ui/05-round-summary.md`.
//!
//! When the next round is built it starts behind the open summary; the game
//! screen shows the summary until the player closes it (round-flow §11
//! step 3).

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use abyssal_l10n::TextStore;
use abyssal_ui::Color;
use abyssal_ui::hud::machines::frame::label_value;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::round_summary::{
    BLUE, DARK_ORANGE, DARK_RED, GREEN, RED, RoundSummaryUi, SpriteDef, SummaryAction,
    SummaryCrewRow, SummaryMissionRow, SummaryModel, SummaryTeam,
};
use abyssal_ui::{InputEvent, UiDrawList, UiResources};
use abyssal_world::campaign::RoundSummary;
use abyssal_world::campaign::summary::{CrewRow, CrewStatus};
use crossbeam_channel::TryRecvError;

use super::flow::{Flow, FlowCommand, FlowState, Screens};
use super::render::Frame;
use crate::view::tab_campaign::{Sources, faction_view};

/// How the summary screen ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryExit {
    /// The window closed.
    Closed,
    /// The flow left the summary state.
    Left,
}

/// Game texts of the active language.
struct Texts(TextStore);

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.0
            .get_pinned(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

/// The summary with its texts in the player's language (round-flow §12):
/// `content` gives icons and colours, `language` the colon rule.
fn model(s: &RoundSummary, t: &Texts, content: &super::Content, language: &str) -> SummaryModel {
    let slot = |name: &str, fallback| content.styles.color(name).unwrap_or(fallback);
    let root = &content.install_root;
    let resolver = abyssal_platform::CaseInsensitiveResolver::new();
    // Content paths, or files that are already resolved.
    let find = |raw: &str| {
        let p = std::path::Path::new(raw);
        if p.is_absolute() {
            Some(p.to_path_buf())
        } else {
            resolver.resolve(&root.join(raw)).map(|r| r.path)
        }
    };
    let mut sizes = HashMap::default();
    let header = t
        .game(s.header.key)
        .replace("[sub]", &s.header.sub)
        .replace("[location]", &s.header.location)
        .replace("[worldsteps]", &s.world_steps.to_string());
    let accused = s.traitor.as_ref().and_then(|t| t.accused.clone());
    let blamed = |name: String| t.game("traitor.blameresult").replace("[name]", &name);
    let mut row = |r: &CrewRow| {
        let (status, color) = match &r.status {
            CrewStatus::Ok => (t.game("StatusOK"), slot("Green", GREEN)),
            CrewStatus::Injured => (t.game("Injured"), DARK_ORANGE),
            CrewStatus::Unconscious => (t.game("Unconscious"), DARK_ORANGE),
            CrewStatus::NewHire => (t.game("CampaignCrew.NewHire"), slot("Blue", BLUE)),
            CrewStatus::Unknown => (t.game("CauseOfDeathDescription.Unknown"), DARK_RED),
            CrewStatus::Dead(k) => (t.game(k), DARK_RED),
        };
        let job = r.job.as_deref().and_then(|j| content.crew.jobs.get(j));
        let [red, green, blue, alpha] = job.map_or([255; 4], |j| j.ui_color);
        let icon = job.and_then(|j| j.icon.as_ref());
        SummaryCrewRow {
            name: r.name.clone(),
            job: r
                .job
                .as_deref()
                .map(|j| t.game(&format!("JobName.{j}")))
                .unwrap_or_default(),
            icon: icon.and_then(|el| crate::view::crew::sprite_icon(el, &find, &mut sizes)),
            name_color: Color::rgba(red, green, blue, alpha),
            status,
            status_color: color,
            own: r.controlled,
            counts: None,
            accused: accused.clone().filter(|a| *a == r.name).map(blamed),
        }
    };
    let crew = s.crew.iter().map(&mut row).collect();
    let teams = s.duel.as_ref().map(|duel| {
        duel.teams.each_ref().map(|team| {
            let result = team.won.map(|won| {
                if won {
                    (t.game("pvpmode.victory"), slot("Green", GREEN))
                } else {
                    (t.game("pvpmode.defeat"), slot("Red", RED))
                }
            });
            SummaryTeam {
                title: team.name.clone(),
                result,
                counts: duel.counts,
                crew: { team.crew.iter() }
                    .map(|f| SummaryCrewRow {
                        counts: duel
                            .counts
                            .then(|| [f.kills, f.deaths].map(|n| n.to_string())),
                        ..row(&f.row)
                    })
                    .collect(),
            }
        })
    });
    let mut sources = Sources {
        text: &|k| t.game_opt(k),
        icon: &mut |el| crate::view::crew::sprite_icon(el, &find, &mut sizes),
        factions: &content.factions,
        colon: &|label, value| label_value(label, value, language),
    };
    let factions = s
        .reputation
        .iter()
        .filter_map(|r| {
            let p = content.factions.get(&r.faction)?;
            let values = [r.value, r.start];
            Some(faction_view(p, values, r.notice.as_ref(), &mut sources))
        })
        .collect();
    let steps = (s.world_steps > 0).then(|| {
        let key = if s.world_steps == 1 {
            "timeonmission.valuesingular"
        } else {
            "timeonmission.valueplural"
        };
        (
            t.game("timeonmission.label"),
            t.game(key)
                .replace("[worldsteps]", &s.world_steps.to_string()),
        )
    });
    let missions = s
        .missions
        .iter()
        .map(|m| {
            let reputation = m
                .reputation
                .as_ref()
                .map(|(label, value)| label_value(label, value, language));
            SummaryMissionRow {
                header: m.header.clone(),
                difficulty: m.difficulty,
                texts: reputation.into_iter().chain(m.texts.clone()).collect(),
                icon: content.map.missions.get(&m.identifier).and_then(|p| {
                    let el = &p.presentation.icon.as_ref()?.element;
                    // The content already names the resolved file.
                    let sprite = SpriteDef::parse(el, &|raw| Some(PathBuf::from(raw)));
                    let [r, g, b, a] = p.icon_color();
                    Some((sprite, Color::rgba(r, g, b, a)))
                }),
                state: m.state,
                traitor: None,
            }
        })
        .collect();
    let red = slot("Red", DARK_RED);
    let events = s
        .events
        .iter()
        .filter_map(|e| {
            let p = content.events.prefab(&e.event)?;
            let [r, g, b, a] = p.icon_color;
            let ended = s
                .traitor
                .as_ref()
                .filter(|t| t.event.eq_ignore_ascii_case(&e.event));
            Some(SummaryMissionRow {
                header: event_name(p, &|k| t.game_opt(k)),
                difficulty: event_difficulty(p),
                texts: e.texts.clone(),
                icon: p.icon.as_ref().map(|el| {
                    let sprite = SpriteDef::parse(el, &find);
                    (sprite, Color::rgba(r, g, b, a))
                }),
                state: ended.map(|t| t.done).or(e.state),
                traitor: Some(red),
            })
        })
        .collect();
    let accusation = s.traitor.as_ref().and_then(|told| {
        let name = told.accused.as_ref()?;
        let how = match (told.right, told.done) {
            (true, true) => "traitor.blameresult.correct.objectivesuccessful",
            (true, false) => "traitor.blameresult.correct.objectivefailed",
            (false, _) => "traitor.blameresult.failure",
        };
        let mut texts = vec![blamed(name.clone()), t.game(how)];
        if told.penalty > 0 {
            let cost = abyssal_ui::screens::new_game::group_thousands(i64::from(told.penalty));
            texts.push(
                t.game("traitor.blameresult.failure.penalty")
                    .replace("[money]", &cost),
            );
        }
        Some(SummaryMissionRow {
            texts,
            state: Some(told.right),
            traitor: Some(red),
            ..SummaryMissionRow::default()
        })
    });
    SummaryModel {
        header,
        missions,
        events,
        accusation,
        crew_title: t.game("crew"),
        reputation_title: t.game("reputation"),
        crew,
        teams,
        factions,
        steps,
        no_mission: t.game("nomission"),
        game_over: s.game_over,
        close: t.game("Close"),
        quit: t.game("QuitButton"),
        load: t.game("LoadGameButton"),
    }
}

/// An event's name (`events.md` §2.3).
pub(crate) fn event_name(
    p: &abyssal_content::events::EventPrefab,
    text: &dyn Fn(&str) -> Option<String>,
) -> String {
    { Some(&p.name).filter(|n| !n.is_empty()) }
        .and_then(|n| text(n))
        .or_else(|| text(&format!("eventname.{}", p.identifier)))
        .unwrap_or_else(|| p.identifier.clone())
}

/// How many skulls an event has (`events.md` §12.5).
pub(crate) fn event_difficulty(p: &abyssal_content::events::EventPrefab) -> u32 {
    let own = u32::try_from(p.difficulty_icon_count).ok();
    let danger = || p.traitor().map_or(0, |d| d.danger.max(0) as u32);
    own.unwrap_or_else(danger)
}

/// The open summary of a round; the second value is
/// `campaignstartingpleasewait`.
pub fn show(
    s: Option<&RoundSummary>,
    content: &super::Content,
    settings: &abyssal_config::Settings,
    size: (u32, u32),
) -> Result<(RoundSummaryUi, String), abyssal_font::FontError> {
    let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
        .original
        .to_owned();
    let texts = Texts(content.texts.store(&language));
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
    let mut ui = RoundSummaryUi::new(res, size)?;
    if let Some(s) = s {
        ui.open(&model(s, &texts, content, &language), &texts);
    }
    Ok((ui, texts.game("campaignstartingpleasewait")))
}

/// Runs the summary screen while the flow is in `Summary` or `GameOver`.
pub fn run(screens: &mut Screens, flow: &mut Flow, closing: &AtomicBool) -> SummaryExit {
    let shown = show(
        flow.summary(),
        &screens.content,
        &screens.settings,
        screens.size,
    );
    let (mut ui, waiting) = match shown {
        Ok(u) => u,
        Err(e) => {
            tracing::error!("round summary: {e}");
            return SummaryExit::Left;
        }
    };
    ui.set_closable(false);
    // The mouse may rest since the round: the cursor shows at once.
    if let Some(ev) = screens.input.pointer() {
        ui.event(&ev);
    }
    let rate = screens.rate_hz.clone();
    let mut last = Instant::now();
    let mut next = Instant::now();
    loop {
        if closing.load(Ordering::Relaxed) {
            return SummaryExit::Closed;
        }
        flow.poll();
        for e in flow.take_events() {
            tracing::debug!("flow: {e:?}");
        }
        let state = flow.state();
        let ready = match state {
            FlowState::Summary { ready } => ready,
            FlowState::GameOver => false,
            _ => return SummaryExit::Left,
        };
        ui.set_waiting(
            (matches!(state, FlowState::Summary { ready: false })).then_some(waiting.as_str()),
        );
        loop {
            match screens.input.try_recv() {
                Ok(ev) => {
                    if let InputEvent::Resized(w, h) = ev
                        && w > 0
                        && h > 0
                    {
                        screens.size = (w, h);
                    }
                    ui.event(&ev);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return SummaryExit::Closed,
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        if let Some(s) = &mut screens.sound {
            s.update(dt);
        }
        match ui.update(dt, false) {
            Some(SummaryAction::Quit) => {
                if let Err(e) = flow.command(FlowCommand::Quit) {
                    tracing::warn!("{e}");
                }
                return SummaryExit::Left;
            }
            Some(SummaryAction::Load) => {
                if let Err(e) = flow.command(FlowCommand::Reload) {
                    tracing::warn!("{e}");
                }
                return SummaryExit::Left;
            }
            Some(SummaryAction::Close) | None => {}
        }
        if ready {
            ui.set_waiting(None);
            ui.set_closable(true);
            screens.summary = Some(Box::new(ui));
            return match flow.command(FlowCommand::RoundShown) {
                Ok(()) => SummaryExit::Left,
                Err(e) => {
                    tracing::warn!("{e}");
                    SummaryExit::Left
                }
            };
        }
        let mut list = UiDrawList::new(screens.size);
        if let Some(p) = &screens.backdrop {
            crate::view::cinematics::picture(&mut list, p, 1.0, [0.0; 2], [1.0; 4]);
        }
        ui.draw(&mut list, true);
        screens.frames.write(Frame {
            ui: list,
            world: None,
            loading: false,
            videos: Vec::new(),
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

#[cfg(test)]
#[path = "summary_tests.rs"]
mod tests;
