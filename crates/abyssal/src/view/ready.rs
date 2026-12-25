// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ready check on the game screen: when its button is there, what it asks, who has said what, and
//! the tick of its last seconds.
//!
//! Rules: `docs/specs/net-campaign.md` §9.1.

use std::path::PathBuf;

use abyssal_config::Settings;
use abyssal_core::collections::HashMap;
use abyssal_net::campaign::ready_check::ReadyAnswer;
use abyssal_net::client_session::ReadyCheckView;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::EntityId;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::ready::{ReadyAction, ReadyButton, ReadyHud, ReadyPerson, ReadyView};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::round::RoundView;

use super::store::Texts;
use crate::play::online::link::Link;

// Matches original behaviour.
/// Seconds between two checks of this player.
const COOLDOWN: f64 = 60.0;
/// Seconds of a round before the button appears.
const APPEARS_AFTER: f32 = 10.0;

/// The ready check on the screen.
pub struct ReadyChecks {
    hud: ReadyHud,
    texts: Texts,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
    job_icons: HashMap<String, Option<Icon>>,
    /// When this player may ask again.
    again: f64,
    /// The second of the check that ticked last.
    ticked: i32,
}

impl ReadyChecks {
    /// Without a check.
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
            styles: std::sync::Arc::clone(&content.styles),
            fonts: std::sync::Arc::clone(&content.fonts),
            install_root: std::sync::Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve: Box<super::screen_effects::ContentResolve> =
            Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path));
        Ok(Self {
            hud: ReadyHud::new(res, size)?,
            texts: Texts(content.texts.store(&language)),
            resolve,
            sizes: HashMap::default(),
            job_icons: HashMap::default(),
            again: 0.0,
            ticked: 1,
        })
    }

    /// A window event; true if it belongs to the ready check alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.hud.event(ev)
    }

    /// The pointer is over it.
    pub fn mouse_on(&self) -> bool {
        self.hud.mouse_on()
    }

    /// One frame. `hud`: the HUD is shown; `shift`: how far the button that ends the round is moved
    /// down.
    pub fn frame(
        &mut self,
        link: &mut Link,
        view: &RoundView<'_>,
        dt: f32,
        hud: bool,
        shift: i32,
    ) -> Vec<UiSound> {
        let now = link.now();
        let leaves = view.campaign.button.is_some() && view.campaign.duration > APPEARS_AFTER;
        let button = (hud && leaves && view.session.is_some()).then_some(ReadyButton {
            wait: (self.again - now).max(0.0) as f32,
            longest: COOLDOWN as f32,
            shift,
        });
        let check = link.session.ready_check().cloned();
        let shown = check.as_ref().map(|c| self.view(link, view, c, now));
        let mut sounds = Vec::new();
        match self.hud.frame(dt, button, shown.as_ref(), &self.texts) {
            Some(ReadyAction::Ask) => {
                // One at a time.
                if check.as_ref().is_none_or(|c| c.over) {
                    self.again = now + COOLDOWN;
                    link.session.start_ready_check();
                }
            }
            Some(ReadyAction::Answer(yes)) => link.session.answer_ready_check(yes),
            None => {}
        }
        match &check {
            Some(c) if !c.over => {
                let second = (now - c.since).ceil() as i32;
                if second > self.ticked {
                    self.ticked = second;
                    if self.hud.asks() {
                        sounds.push(UiSound::PopupMenu);
                    }
                }
            }
            _ => self.ticked = 1,
        }
        sounds.extend(self.hud.take_sounds());
        sounds
    }

    fn view(
        &mut self,
        link: &Link,
        view: &RoundView<'_>,
        check: &ReadyCheckView,
        now: f64,
    ) -> ReadyView {
        let t = &self.texts;
        let question = if check.author.trim().is_empty() {
            t.game("readycheck.serverbody")
        } else {
            t.game("readycheck.body").replace("[player]", &check.author)
        };
        let lobby = link.session.lobby();
        let mut people = Vec::new();
        for (id, answer) in &check.answers {
            let Some(client) = lobby.clients.iter().find(|c| c.session_id == *id) else {
                continue;
            };
            let info = view.sim.character_info(EntityId(client.character_id));
            let job = info.and_then(|i| i.job.as_ref()).map(|j| &j.prefab);
            let color = job.map(|j| {
                let [r, g, b, a] = j.ui_color;
                Color::rgba(r, g, b, a)
            });
            let icon = job.and_then(|j| {
                let (resolve, sizes) = (&*self.resolve, &mut self.sizes);
                let make = || super::crew::sprite_icon(j.icon.as_ref()?, resolve, sizes);
                { self.job_icons.entry(j.identifier.clone()) }
                    .or_insert_with(make)
                    .clone()
            });
            people.push(ReadyPerson {
                name: client.name.clone(),
                color,
                icon,
                ready: match answer {
                    ReadyAnswer::None => None,
                    ReadyAnswer::Yes => Some(true),
                    ReadyAnswer::No => Some(false),
                },
            });
        }
        ReadyView {
            number: check.since.to_bits(),
            question,
            time: ((now - check.since) / f64::from(check.seconds.max(1))) as f32,
            answered: check.mine != ReadyAnswer::None,
            over: check.over,
            people,
        }
    }

    /// Draws it.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hud.draw(list);
    }
}
