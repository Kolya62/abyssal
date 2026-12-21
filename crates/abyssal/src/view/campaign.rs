// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign part of the game screen: the per-tick session update
//! (reputation hooks, crew-dead timer, automatic transitions), the
//! end-round button and the destination picker, and reputation notices.
//!
//! Rules: `docs/specs/round-flow.md` §7.3, §7.6, §7.8;
//! `docs/specs/reputation.md` §5. The destination picker stands in for the
//! campaign map's destination choice until the map screen exists
//! (`campaign-ui/01-campaign-map.md`).

use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_l10n::TextStore;
use abyssal_ui::screens::round_summary::{EndRoundAction, EndRoundUi};
use abyssal_ui::{InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::campaign::round_state::{self, RoundNotice, SessionSignal};
use abyssal_world::campaign::transition::{TransitionKind, select_from};
use abyssal_world::round::RoundView;

use crate::play::flow::ViewAction;

/// The game screen's campaign controls.
pub struct CampaignHud {
    end: EndRoundUi,
    texts: TextStore,
    /// Location indices of the picker's entries.
    picker: Vec<usize>,
    /// The location the picker selects from.
    picker_from: Option<usize>,
    /// The wallet balance seen last (money messages).
    balance: Option<i32>,
}

fn text(t: &TextStore, key: &str) -> String {
    t.get_pinned(key)
        .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
}

impl CampaignHud {
    /// The controls of a round.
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
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        Ok(Self {
            end: EndRoundUi::new(res, size)?,
            texts: TextStore::build(&content.text_files, &language),
            picker: Vec::new(),
            picker_from: None,
            balance: None,
        })
    }

    /// Input; true when the controls took it.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        let taken = self.end.event(ev);
        if matches!(ev, InputEvent::Button { .. }) {
            tracing::debug!(target: "abyssal::campaign_hud", "{ev:?} taken {taken}");
        }
        taken
    }

    /// After every simulation tick (round-flow §7.3 steps 6–7).
    pub fn tick(view: &mut RoundView<'_>, dt: f32) -> Option<ViewAction> {
        view.session.as_ref()?;
        let content = view.campaign.content.clone()?;
        match round_state::update(view, &content, dt) {
            SessionSignal::None => None,
            SessionSignal::Transition(kind) => Some(ViewAction::EndRound(kind)),
            SessionSignal::GameOver => Some(ViewAction::CrewDead),
        }
    }

    /// Every frame: the button's label and the clicks (§7.6). Returns the
    /// sounds to play and the action.
    pub fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
    ) -> (Vec<UiSound>, Option<ViewAction>) {
        if view.session.is_none() {
            self.end.set_label(None);
            return (Vec::new(), None);
        }
        let label = view
            .campaign
            .button
            .as_ref()
            .map(|(key, loc)| text(&self.texts, key).replace("[locationname]", loc));
        self.end
            .set_label(label.as_deref().filter(|_| !self.end.picker_open()));
        let action = self.end.update(dt);
        if action.is_some() {
            tracing::debug!(target: "abyssal::campaign_hud", "{action:?}");
        }
        let mut out = None;
        match action {
            Some(EndRoundAction::Clicked) => out = self.click(view),
            Some(EndRoundAction::Destination(i)) => {
                self.end.close_picker();
                if let (Some(&to), Some(from)) = (self.picker.get(i), self.picker_from)
                    && let Some(s) = view.session.as_deref_mut()
                {
                    select_from(&mut s.map, from, to);
                    if let Some(content) = view.campaign.content.clone() {
                        round_state::refresh_transition(view, &content);
                    }
                    let a = &view.campaign.available;
                    if a.next.is_some() && a.kind != TransitionKind::None {
                        out = Some(ViewAction::EndRound(a.kind));
                    } else {
                        tracing::warn!(
                            "no transition to the chosen destination yet ({})",
                            a.kind.name()
                        );
                    }
                }
            }
            Some(EndRoundAction::Cancel) => self.end.close_picker(),
            None => {}
        }
        (self.end.take_sounds(), out)
    }

    /// The button's click (§7.6): *back* and *next* end the round now;
    /// otherwise the map opens (here: the destination picker).
    fn click(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let a = view.campaign.available.clone();
        tracing::info!(
            "end-round button: {} (next level: {})",
            a.kind.name(),
            a.next.is_some()
        );
        if matches!(a.kind, TransitionKind::Back | TransitionKind::Next) && a.next.is_some() {
            return Some(ViewAction::EndRound(a.kind));
        }
        let s = view.session.as_deref()?;
        // The displayed location: the level's end location after reaching
        // the end exit of a connection level, else the current one.
        let from = if a.at_end && a.kind == TransitionKind::NextEmpty {
            view.campaign.level.end.or(s.map.current_location)
        } else {
            s.map.current_location
        }?;
        let loc = s.map.locations.get(from)?;
        let mut entries = Vec::new();
        self.picker.clear();
        for &c in &loc.connections {
            let Some(conn) = s.map.connections.get(c) else {
                continue;
            };
            if conn.locked {
                continue;
            }
            let other = conn.other(from);
            if let Some(o) = s.map.locations.get(other) {
                let mark = if s.map.selected_location == Some(other) {
                    " ●"
                } else {
                    ""
                };
                entries.push(format!("{}{mark}", o.display_name));
                self.picker.push(other);
            }
        }
        self.picker_from = Some(from);
        self.end.open_picker(
            &text(&self.texts, "Destination"),
            &entries,
            &text(&self.texts, "cancel"),
        );
        None
    }

    /// Notices as HUD messages with their colours: reputation changes
    /// (`reputation.md` §5: green gain, red loss), skill levels
    /// (`character-info.md` §4.6 step 6: green, orange for a whole level in
    /// one step) and wallet changes (`round-flow.md` §18.1: yellow gain,
    /// red loss).
    pub fn notices(&mut self, view: &mut RoundView<'_>) -> Vec<(String, abyssal_ui::Color)> {
        use abyssal_ui::Color;
        const GREEN: Color = Color::rgba(0, 255, 0, 255);
        const RED: Color = Color::rgba(255, 0, 0, 255);
        const ORANGE: Color = Color::rgba(255, 140, 0, 255);
        const YELLOW: Color = Color::rgba(255, 255, 0, 255);
        let mut out: Vec<(String, Color)> = view
            .campaign
            .take_notices()
            .into_iter()
            .map(|n| match n {
                RoundNotice::Skill {
                    skill, level, big, ..
                } => (
                    format!(
                        "+{} {}",
                        level.floor() as i32,
                        text(&self.texts, &format!("SkillName.{skill}"))
                    ),
                    if big { ORANGE } else { GREEN },
                ),
                RoundNotice::Reputation(c) => {
                    let name = text(&self.texts, &format!("faction.{}", c.faction));
                    (
                        format!(
                            "{} {:+}",
                            text(&self.texts, "reputationgainnotification")
                                .replace("[reputationname]", &name),
                            c.increase()
                        ),
                        if c.increase() > 0 { GREEN } else { RED },
                    )
                }
            })
            .collect();
        let balance = view
            .session
            .as_deref()
            .and_then(|s| s.campaign())
            .map(|c| c.wallet.balance);
        if let (Some(old), Some(new)) = (self.balance, balance)
            && old != new
        {
            let amount = abyssal_ui::screens::new_game::group_thousands(i64::from(new - old).abs());
            let money = text(&self.texts, "currencyformat").replace("[credits]", &amount);
            let (key, color) = if new > old {
                ("moneygainformat", YELLOW)
            } else {
                ("moneyloseformat", RED)
            };
            out.push((text(&self.texts, key).replace("[money]", &money), color));
        }
        self.balance = balance;
        out
    }

    /// Draws the controls (without a cursor: the HUD draws it last).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.end.draw(list);
    }

    /// The mouse is on the end-round button or the destination picker.
    pub fn mouse_on_ui(&self) -> bool {
        self.end.mouse_on_ui()
    }

    /// The cursor the controls ask for while the mouse is on them.
    pub fn cursor_kind(&self) -> Option<abyssal_ui::CursorKind> {
        self.end.cursor_kind()
    }
}
