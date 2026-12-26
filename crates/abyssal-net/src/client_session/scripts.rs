// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What scripts of mods learn of a client's session, and what they ask it for.
//!
//! Rules: `docs/specs/lua-mods.md` §9.

use super::*;
use crate::round_scripts::{ScriptClient, ScriptNews, ScriptWishes};
use crate::script_messages::{ClientNames, ScriptMessage};

/// How many messages wait for the scripts at most.
const MOST_MAIL: usize = 10_000;

/// The messages of scripts. There is none while this machine runs no scripts.
#[derive(Debug, Default)]
pub(super) struct ScriptDesk {
    names: ClientNames,
    mail: Vec<(Option<u8>, ScriptMessage)>,
}

impl<S: Datagram> ClientSession<S> {
    /// Scripts will run in the round that is about to be built. The server is told so once; what
    /// its scripts send from now on waits for ours.
    pub fn use_scripts(&mut self) {
        if self.scripts.is_none() {
            self.scripts = Some(ScriptDesk::default());
            self.post(&ClientNames::sync(), true);
        }
    }

    /// A message of the server's scripts.
    pub(super) fn read_script(&mut self, payload: Vec<u8>) {
        let Some(desk) = &mut self.scripts else {
            return;
        };
        match desk.names.read(payload) {
            Ok(messages) => {
                let room = MOST_MAIL.saturating_sub(desk.mail.len());
                let messages = messages.into_iter().map(|m| (None, m));
                desk.mail.extend(messages.take(room));
            }
            Err(e) => tracing::warn!("a broken message of scripts: {e}"),
        }
    }

    fn post(&mut self, bytes: &[u8], reliable: bool) {
        let how = if reliable {
            DeliveryMethod::Reliable
        } else {
            DeliveryMethod::Unreliable
        };
        self.peer.send(bytes, how, true);
    }

    /// What the scripts have not heard of yet.
    pub fn script_news(&mut self) -> ScriptNews {
        let lobby = &self.lobby;
        let clients = { lobby.clients.iter() }
            .map(|c| ScriptClient {
                id: c.session_id,
                name: c.name.clone(),
                character: (c.character_id != 0).then_some(EntityId(c.character_id)),
                rights: if c.is_owner {
                    permission::ALL
                } else {
                    { lobby.permissions.get(&c.session_id) }.map_or(0, |p| p.permissions)
                },
                owner: c.is_owner,
                in_game: c.in_game,
                spectates: c.session_id == lobby.my_session_id && self.me.spectate,
                ping: { lobby.pings.get(&c.session_id) }.copied().unwrap_or(0),
            })
            .collect();
        ScriptNews {
            clients,
            me: Some(lobby.my_session_id),
            messages: { self.scripts.as_mut() }
                .map(|desk| std::mem::take(&mut desk.mail))
                .unwrap_or_default(),
        }
    }

    /// Sends what the scripts want to be sent. Their chat and their commands are the owner's
    /// business.
    pub fn script_wishes(&mut self, wishes: &ScriptWishes) {
        let Some(desk) = &self.scripts else {
            return;
        };
        let mut all = Vec::new();
        for name in &wishes.listens {
            all.extend(desk.names.listen(name).map(|bytes| (bytes, true)));
        }
        for post in &wishes.posts {
            let mut w = desk.names.start(&post.name);
            w.write_bytes(&post.body);
            all.push((w.finish(), post.reliable));
        }
        for (bytes, reliable) in all {
            self.post(&bytes, reliable);
        }
    }
}
