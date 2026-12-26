// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What scripts of mods learn of the server's session, and what they ask it for.
//!
//! Rules: `docs/specs/lua-mods.md` §9.

use super::*;
use crate::round_scripts::{ScriptClient, ScriptLine, ScriptNews, ScriptWishes};
use crate::script_messages::{Heard, ScriptMessage, ServerNames};

/// How many messages wait for the scripts at most.
const MOST_MAIL: usize = 10_000;

/// The messages of scripts. There is none on a server whose mods run no scripts.
#[derive(Debug, Default)]
pub(super) struct ScriptDesk {
    names: ServerNames,
    /// What has come for the scripts, and from whom.
    mail: Vec<(Option<u8>, ScriptMessage)>,
}

impl<S: Datagram> ServerSession<S> {
    /// This server's mods run scripts: messages of theirs are passed on. Without this they are
    /// ignored, as the original does it.
    pub fn use_scripts(&mut self) {
        self.scripts = Some(ScriptDesk::default());
    }

    /// A message of a client's scripts.
    pub(super) fn read_script(&mut self, k: usize, payload: &[u8]) -> NetResult<()> {
        let Some(desk) = &mut self.scripts else {
            return Ok(());
        };
        let client = &mut self.clients[k];
        client.runs_scripts = true;
        // By account, so that coming back does not help; by address while nobody proves theirs.
        let known = client.who.accounts.first();
        let account = known.map_or_else(|| client.who.endpoint.to_string(), |a| format!("{a:?}"));
        let id = client.id;
        match desk.names.read(payload.to_vec(), &account)? {
            Heard::Nothing => {}
            Heard::Message(message) => {
                // Scripts run only in rounds.
                if matches!(self.phase, Phase::Round(_)) && desk.mail.len() < MOST_MAIL {
                    desk.mail.push((Some(id), message));
                }
            }
            Heard::TellAll(bytes) => self.post(None, &bytes, true),
            Heard::Answer(bytes) => self.post(Some(id), &bytes, true),
        }
        Ok(())
    }

    /// Sends the bytes to one client, or to all that run scripts.
    fn post(&mut self, to: Option<u8>, bytes: &[u8], reliable: bool) {
        let how = if reliable {
            DeliveryMethod::Reliable
        } else {
            DeliveryMethod::Unreliable
        };
        for client in &self.clients {
            if client.runs_scripts && to.is_none_or(|id| id == client.id) {
                self.peer.send(client.who.endpoint, bytes, how, true);
            }
        }
    }

    /// What the scripts have not heard of yet.
    pub fn script_news(&mut self) -> ScriptNews {
        let round = match &self.phase {
            Phase::Round(running) => Some(&running.round),
            _ => None,
        };
        let clients = { self.clients.iter() }
            .map(|c| ScriptClient {
                id: c.id,
                name: c.name.clone(),
                character: round.and_then(|r| r.character(c.id)),
                rights: if c.owner {
                    permission::ALL
                } else {
                    c.rights.flags
                },
                owner: c.owner,
                in_game: c.in_game,
                spectates: c.spectate,
                ping: c.ping,
            })
            .collect();
        ScriptNews {
            clients,
            me: None,
            messages: { self.scripts.as_mut() }
                .map(|desk| std::mem::take(&mut desk.mail))
                .unwrap_or_default(),
        }
    }

    /// Does what the scripts want.
    pub fn script_wishes(&mut self, wishes: ScriptWishes, mut sim: Option<&mut Simulation>) {
        for name in wishes.listens {
            let told = { self.scripts.as_mut() }.and_then(|desk| desk.names.listen(&name));
            if let Some(bytes) = told {
                self.post(None, &bytes, true);
            }
        }
        for post in wishes.posts {
            let Some(desk) = &self.scripts else {
                break;
            };
            let mut w = desk.names.start(&post.name);
            w.write_bytes(&post.body);
            self.post(post.to, &w.finish(), post.reliable);
        }
        for line in wishes.lines {
            self.script_line(line);
        }
        for (client, character) in wishes.control {
            let (Phase::Round(running), Some(sim)) = (&mut self.phase, sim.as_deref_mut()) else {
                continue;
            };
            match character {
                Some(c) => running.round.put_in_control(sim, client, c, false),
                None => running.round.take_character(sim, client),
            }
        }
    }

    fn script_line(&mut self, line: ScriptLine) {
        // An order is more than its text, and the log has its own way.
        if matches!(
            line.kind,
            ChatMessageType::Order | ChatMessageType::ServerLog
        ) {
            return;
        }
        let none = PlayerConnectionChangeType::None;
        let message = ServerChatMessage {
            sender_name: line.sender,
            custom_color: line.color,
            ..server_says(line.kind, &line.text, none)
        };
        for k in 0..self.clients.len() {
            if line.to.is_none_or(|id| id == self.clients[k].id) {
                self.queue(k, message.clone());
            }
        }
        if line.to.is_none() {
            self.note(LogKind::Chat, &line.text);
        }
    }
}
