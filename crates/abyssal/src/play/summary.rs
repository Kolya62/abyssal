// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The summary screen between campaign rounds and the game-over summary:
//! the round summary built from the flow's summary record, the waiting
//! text while the next round builds, and the buttons' commands.
//!
//! Rules: `docs/specs/round-flow.md` §11–§13, `docs/specs/campaign-ui/05-round-summary.md`.
//!
//! Abyssal simplification (round-flow §28): the next round starts when the
//! player closes the summary after the build finished, instead of running
//! behind the open summary.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use abyssal_l10n::TextStore;
use abyssal_ui::Color;
use abyssal_ui::screens::round_summary::{
    BLUE, DARK_ORANGE, DARK_RED, GREEN, RoundSummaryUi, SummaryAction, SummaryCrewRow,
    SummaryModel, SummaryReputationRow,
};
use abyssal_ui::{InputEvent, Key, MouseButton, UiDrawList, UiResources};
use abyssal_world::campaign::RoundSummary;
use abyssal_world::campaign::summary::CrewStatus;
use crossbeam_channel::TryRecvError;

use super::flow::{Flow, FlowCommand, FlowState, Screens};
use super::render::Frame;

/// How the summary screen ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryExit {
    /// The window closed.
    Closed,
    /// The flow left the summary state.
    Left,
}

fn text(t: &TextStore, key: &str) -> String {
    t.get_pinned(key)
        .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
}

/// The reputation band name (`reputation.md` §1).
fn band(normalized: f32) -> &'static str {
    if normalized < 0.2 {
        "reputationverylow"
    } else if normalized < 0.4 {
        "reputationlow"
    } else if normalized < 0.6 {
        "reputationneutral"
    } else if normalized < 0.8 {
        "reputationhigh"
    } else {
        "reputationveryhigh"
    }
}

/// The summary's texts in the player's language (round-flow §12).
pub fn model(s: &RoundSummary, t: &TextStore) -> SummaryModel {
    let header = text(t, s.header.key)
        .replace("[sub]", &s.header.sub)
        .replace("[location]", &s.header.location)
        .replace("[worldsteps]", &s.world_steps.to_string());
    let crew = s
        .crew
        .iter()
        .map(|r| {
            let (status, color) = match &r.status {
                CrewStatus::Ok => (text(t, "StatusOK"), GREEN),
                CrewStatus::Injured => (text(t, "Injured"), DARK_ORANGE),
                CrewStatus::Unconscious => (text(t, "Unconscious"), DARK_ORANGE),
                CrewStatus::NewHire => (text(t, "CampaignCrew.NewHire"), BLUE),
                CrewStatus::Unknown => (text(t, "CauseOfDeathDescription.Unknown"), DARK_RED),
                CrewStatus::Dead(k) => (text(t, k), DARK_RED),
            };
            SummaryCrewRow {
                name: r.name.clone(),
                job: r
                    .job
                    .as_deref()
                    .map(|j| text(t, &format!("JobName.{j}")))
                    .unwrap_or_default(),
                name_color: Color::rgba(255, 255, 255, 255),
                status,
                status_color: color,
                own: r.controlled,
            }
        })
        .collect();
    let reputation = s
        .reputation
        .iter()
        .map(|r| {
            let (min, max) = r.range;
            let normalized = if max > min {
                (r.value - min) / (max - min)
            } else {
                0.0
            };
            let value = text(t, "reputationformat")
                .replace("[reputationname]", &text(t, band(normalized)))
                .replace("[reputationvalue]", &(r.value as i32).to_string());
            SummaryReputationRow {
                name: text(t, &format!("faction.{}", r.faction)),
                value,
                change: r.value as i32 - r.start as i32,
            }
        })
        .collect();
    let steps = (s.world_steps > 0).then(|| {
        let key = if s.world_steps == 1 {
            "timeonmission.valuesingular"
        } else {
            "timeonmission.valueplural"
        };
        (
            text(t, "timeonmission.label"),
            text(t, key).replace("[worldsteps]", &s.world_steps.to_string()),
        )
    });
    SummaryModel {
        header,
        crew_title: text(t, "crew"),
        reputation_title: text(t, "reputation"),
        crew,
        reputation,
        steps,
        no_mission: text(t, "nomission"),
        game_over: s.game_over,
        close: text(t, "Close"),
        quit: text(t, "QuitButton"),
        load: text(t, "LoadGameButton"),
    }
}

/// Runs the summary screen while the flow is in `Summary` or `GameOver`.
pub fn run(screens: &mut Screens, flow: &mut Flow, closing: &AtomicBool) -> SummaryExit {
    let language = abyssal_l10n::fluent::effective_language(screens.settings.language.as_deref())
        .original
        .to_owned();
    let texts = TextStore::build(&screens.content.text_files, &language);
    let g = &screens.settings.graphics;
    let res = UiResources {
        styles: Arc::new(screens.content.styles.clone()),
        fonts: Arc::new(screens.content.fonts.clone()),
        install_root: Arc::from(screens.content.install_root.as_path()),
        language: language.clone(),
        hud_scale: g.hud_scale,
        inventory_scale: g.inventory_scale,
        text_scale: g.text_scale,
    };
    let mut ui = match RoundSummaryUi::new(res, screens.size) {
        Ok(u) => u,
        Err(e) => {
            tracing::error!("round summary: {e}");
            return SummaryExit::Left;
        }
    };
    if let Some(s) = flow.summary() {
        ui.open(&model(s, &texts));
    }
    let waiting = text(&texts, "campaignstartingpleasewait");
    let unattended = screens.view.unattended;
    let rate = screens.rate_hz.clone();
    let mut continue_asked = false;
    // Scripted and screenshot runs continue on their own after the summary
    // was shown for two seconds (a script may also click Close).
    let mut shown = 0.0f32;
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
        let mut dismiss = false;
        loop {
            match screens.input.try_recv() {
                Ok(ev) => {
                    if let InputEvent::Resized(w, h) = ev
                        && w > 0
                        && h > 0
                    {
                        screens.size = (w, h);
                    }
                    if matches!(
                        ev,
                        InputEvent::Key {
                            key: Key::Escape,
                            pressed: true,
                            ..
                        } | InputEvent::Button {
                            button: MouseButton::Right,
                            pressed: true
                        }
                    ) {
                        dismiss = true;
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
        shown += dt;
        if unattended && shown >= 2.0 {
            continue_asked = true;
        }
        match ui.update(dt, dismiss) {
            Some(SummaryAction::Close) => continue_asked = true,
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
            None => {}
        }
        if continue_asked && ready {
            ui.close();
            return match flow.command(FlowCommand::RoundShown) {
                Ok(()) => SummaryExit::Left,
                Err(e) => {
                    tracing::warn!("{e}");
                    SummaryExit::Left
                }
            };
        }
        let mut list = UiDrawList::new(screens.size);
        ui.draw(&mut list);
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
