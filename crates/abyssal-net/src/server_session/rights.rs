// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the clients of a [`ServerSession`] may do: finding it when they join, changing it, and
//! telling everybody.
//!
//! Rules: `docs/specs/net-admin.md` §1.

use super::*;
use crate::rights::{Presets, Rights, RightsBook, names_of};

/// Seconds to wait until a client knows whom the news is about.
const PATIENCE: f64 = 10.0;

/// The rights of everybody.
#[derive(Debug, Default)]
pub(super) struct Office {
    presets: Presets,
    book: RightsBook,
    /// What clients still have to be told.
    news: Vec<News>,
}

/// The rights of client `about` have to be told to client `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct News {
    to: u8,
    about: u8,
    until: f64,
}

impl<S: Datagram> ServerSession<S> {
    /// Gives the session the presets and the rights that have been kept. Without this only the owner
    /// has any.
    pub fn set_rights(&mut self, presets: Presets, book: RightsBook) {
        self.office.presets = presets;
        self.office.book = book;
    }

    /// Everybody's rights as they are kept, and the presets they are written with.
    #[must_use]
    pub fn rights(&self) -> (&RightsBook, &Presets) {
        (&self.office.book, &self.office.presets)
    }

    /// What somebody who joins may do.
    pub(super) fn rights_for(&self, who: &Identity, owner: bool) -> Rights {
        if owner {
            return Self::everything();
        }
        let kept = self.office.book.find(&who.all());
        kept.cloned().unwrap_or_else(|| self.office.presets.usual())
    }

    /// The rights of the owner.
    fn everything() -> Rights {
        let commands = crate::server_commands::LIST.iter().map(|c| c.names[0]);
        Rights::new(permission::ALL, commands)
    }

    /// Changes what a client may do, keeps it and tells everybody. The owner's rights stay.
    pub(super) fn give_rights(&mut self, k: usize, rights: Rights) {
        let client = &mut self.clients[k];
        if client.owner || client.rights == rights {
            return;
        }
        client.rights = rights.clone();
        let (id, name, who) = (client.id, client.name.clone(), client.who.best());
        self.office.book.set(&name, who, rights);
        self.events.push_back(HostEvent::RightsChanged);
        // The list says who has any; the settings block depends on some of them.
        self.list_id = self.list_id.wrapping_add(1);
        self.lobby_changed();
        for to in self.clients.iter().map(|c| c.id).collect::<Vec<_>>() {
            self.announce(to, id);
        }
    }

    /// A client asks for other rights of somebody.
    pub(super) fn rights_wanted(&mut self, k: usize, block: &LobbyPermissions) {
        let Some(target) = { self.clients.iter() }.position(|c| c.id == block.session_id) else {
            return;
        };
        if target == k || self.clients[target].owner {
            return;
        }
        let rights = Rights::new(block.permissions, &block.console_commands);
        let line = format!(
            "{} sets the permissions of {} to: {}.",
            self.clients[k].name,
            self.clients[target].name,
            names_of(rights.flags)
        );
        self.log(&line);
        self.give_rights(target, rights);
    }

    /// Somebody has joined: everybody hears what they may do, and they hear it of everybody.
    pub(super) fn tell_permissions(&mut self, of: u8) {
        for other in self.clients.iter().map(|c| c.id).collect::<Vec<_>>() {
            self.announce(other, of);
            if other != of {
                self.announce(of, other);
            }
        }
    }

    fn announce(&mut self, to: u8, about: u8) {
        let known = |n: &News| (n.to, n.about) == (to, about);
        if !self.office.news.iter().any(known) {
            let until = self.now + PATIENCE;
            self.office.news.push(News { to, about, until });
        }
    }

    /// Tells what is due: an original client forgets news of players it does not know, so each has
    /// to have the newest list of them first.
    pub(super) fn step_rights(&mut self) {
        let waits = |s: &Self, n: &News| {
            let to = s.clients.iter().find(|c| c.id == n.to);
            to.is_some_and(|c| is_newer(s.list_id, c.list_id)) && s.now < n.until
        };
        let news = std::mem::take(&mut self.office.news);
        let (later, due) = news.into_iter().partition(|n| waits(self, n));
        self.office.news = later;
        for n in due {
            let place = |id: u8| self.clients.iter().position(|c| c.id == id);
            if let (Some(to), Some(about)) = (place(n.to), place(n.about)) {
                let block = self.clients[about].permissions_block();
                self.send(to, ServerPacketHeader::Permissions, |w| block.write(w));
            }
        }
    }
}

impl Client {
    /// What clients are told of this one's rights.
    pub(super) fn permissions_block(&self) -> LobbyPermissions {
        LobbyPermissions {
            session_id: self.id,
            permissions: self.rights.flags,
            console_commands: self.rights.told_commands(),
        }
    }

    /// Whether the others may throw this one out by a vote.
    pub(super) fn can_be_voted_out(&self) -> bool {
        let staff = permission::KICK | permission::BAN | permission::UNBAN;
        !self.owner && self.rights.flags & staff == 0
    }
}
