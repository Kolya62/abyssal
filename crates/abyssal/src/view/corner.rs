// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The top right corner of a multiplayer round with what the session knows:
//! the vote for ending the round, the server's log, the camera's tick box.
//!
//! Rules: `docs/specs/net-admin.md` §8.1.

use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_net::client_session::permission;
use abyssal_net::server_settings::Setting;
use abyssal_net::vote::ClientVote;
use abyssal_ui::hud::corner::{CornerAction, CornerView, RoundCorner};
use abyssal_ui::{InputEvent, UiDrawList, UiResources, UiSound};

use super::store::Texts;
use crate::play::online::link::Link;

/// What the view knows about this frame.
#[derive(Debug, Clone, Copy)]
pub struct CornerFrame {
    /// The player has a character.
    pub controls: bool,
    /// Something the character uses hides the interface.
    pub hidden: bool,
    /// The campaign's windows are open.
    pub campaign_open: bool,
}

/// The corner on the screen.
pub struct CornerHud {
    corner: RoundCorner,
    texts: Texts,
    /// The player has had a character in this round.
    has_spawned: bool,
}

impl CornerHud {
    /// The corner of a round that begins.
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
            corner: RoundCorner::new(res, size)?,
            texts: Texts(content.texts.store(&language)),
            has_spawned: false,
        })
    }

    /// A window event; true if it belongs to the corner alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.corner.event(ev)
    }

    /// The pointer is over the corner or its window.
    pub fn mouse_on(&self) -> bool {
        self.corner.mouse_on()
    }

    /// Somebody types into the window.
    pub fn has_text_focus(&self) -> bool {
        self.corner.has_text_focus()
    }

    /// One frame. `follows_sub`: whether the free camera goes with the submarine.
    pub fn frame(
        &mut self,
        link: &mut Link,
        now: CornerFrame,
        follows_sub: &mut bool,
        dt: f32,
    ) -> Vec<UiSound> {
        self.has_spawned |= now.controls;
        let lobby = link.session.lobby();
        let may_read = lobby.may(permission::SERVER_LOG);
        let view = CornerView {
            hidden: now.hidden,
            may_vote: self.has_spawned && lobby.settings.on(Setting::AllowEndVoting),
            votes: lobby.votes.end_round.unwrap_or_default(),
            log: may_read.then(|| Arc::clone(&link.log)),
            campaign_open: now.campaign_open,
            follows_sub: (!now.controls).then_some(*follows_sub),
        };
        for action in self.corner.frame(dt, &view, &self.texts) {
            match action {
                CornerAction::EndRound(yes) => link.session.vote(&ClientVote::EndRound(yes)),
                CornerAction::FollowSub(on) => *follows_sub = on,
            }
        }
        self.corner.take_sounds()
    }

    /// Draws the corner.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.corner.draw(list);
    }
}
