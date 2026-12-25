// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The box over the lobby that says what the player may do from now on.
//!
//! Rules: `docs/specs/net-admin.md` §5.

use abyssal_ui::screens::net_lobby::rights_box;

use super::super::admin::rights_of;
use super::*;

impl Desk {
    /// Tells the player that their rights have changed, once they can see it.
    pub(super) fn follow_rights(&mut self, stage: &mut Stage) {
        let Some(link) = &mut self.link else {
            return;
        };
        if !matches!(stage.face, Face::Lobby(_)) || !std::mem::take(&mut link.rights_news) {
            return;
        }
        let lobby = link.session.lobby();
        let (flags, commands) = rights_of(lobby, lobby.my_session_id);
        let (t, ui) = (self.texts(), &mut stage.ui);
        if let Some(old) = stage.rights.take() {
            old.close(ui);
        }
        // What it shows may no longer be true.
        stage.settings.close(ui);
        let view = self.model.rights();
        stage.rights = Some(rights_box(ui, &t, view, flags, &commands));
    }
}

impl Stage {
    /// Closes the box when it has been read.
    pub(super) fn act_rights(&mut self, events: &[UiEvent]) {
        let read = |b: &mut MessageBox| b.clicked(events).is_some();
        if let Some(b) = self.rights.take_if(read) {
            b.close(&mut self.ui);
        }
    }
}
