// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The time between the handshake and the lobby, in which a client sees to it that it plays with
//! the server's content packages.
//!
//! Rules: `docs/specs/net-mods.md` §3.

use std::path::Path;

use super::*;
use crate::mods::told_hash;
use crate::structs::ServerContentPackage;

/// Whether the session waits for its owner to enable the server's packages.
#[derive(Debug, Default)]
pub(super) struct Gate {
    /// The owner looks at the packages of every server.
    wanted: bool,
    /// It is doing so.
    closed: bool,
}

impl Gate {
    /// The handshake is over.
    pub(super) fn handshake_over(&mut self) {
        self.closed = self.wanted;
    }
}

impl<S: Datagram> ClientSession<S> {
    /// Call before [`Self::start`]: after the handshake the session waits until the owner has
    /// compared the packages and says [`Self::mods_settled`]. Without this it takes for granted
    /// that they are the same.
    pub fn compare_mods(&mut self) {
        self.mods.wanted = true;
    }

    /// Whether the owner has to compare the packages, get them and enable them.
    #[must_use]
    pub fn waits_for_mods(&self) -> bool {
        self.mods.closed && self.phase != Phase::Closed
    }

    /// The packages the server plays with.
    #[must_use]
    pub fn server_packages(&self) -> &[ServerContentPackage] {
        self.peer.server_content_packages()
    }

    /// Whether the server sends mods.
    #[must_use]
    pub fn server_sends_mods(&self) -> bool {
        self.peer.allow_mod_downloads()
    }

    /// Asks for a mod, which will be stored in `folder` and come as [`FileNews::Stored`].
    pub fn request_mod(&mut self, package: &ServerContentPackage, folder: &Path) {
        let Some(hash) = told_hash(package) else {
            return;
        };
        self.files.store_mods_in(Some(folder.to_path_buf()));
        let request = FileRequest::Want {
            kind: FileKind::Mod,
            what: Some((package.name.clone(), hash.to_hex())),
        };
        self.send(ClientPacketHeader::FileRequest, |w| request.write(w));
    }

    /// The server's packages are enabled; `subs` are the submarines of this machine with them.
    pub fn mods_settled(&mut self, subs: SubList) {
        self.mods.closed = false;
        self.files.store_mods_in(None);
        self.subs = subs;
        if self.campaign.is_some() {
            // It has been refused until now.
            self.request_save();
        }
        self.events.push_back(SessionEvent::LobbyChanged);
    }

    /// Whether to leave a message alone because it needs the content.
    pub(super) fn too_early(&mut self, header: ServerPacketHeader) -> bool {
        use ServerPacketHeader as H;
        if !self.mods.closed {
            return false;
        }
        match header {
            H::Startgame => self.lobby.round_running = true,
            H::Endgame => self.lobby.round_running = false,
            _ => {}
        }
        !matches!(
            header,
            H::UpdateLobby | H::PingRequest | H::FileTransfer | H::Permissions
        )
    }
}
