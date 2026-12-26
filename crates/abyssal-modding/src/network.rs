// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Messages between the scripts of a server and of its clients, and who is there
//! (`docs/specs/lua-mods.md` §9). `F` is a function of the scripts' language.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::round_scripts::{ScriptClient, ScriptNews, ScriptPost, ScriptWishes};
use abyssal_net::script_messages::ScriptMessage;

/// A message in a script's hands: one it writes, or one it reads. Everybody who holds it holds the
/// same one.
// A lock because values of scripts live in the simulation's world, which may move between threads.
// Only the thread of the simulation ever takes it, so it never waits.
#[derive(Debug, Clone)]
pub struct Message(Arc<Mutex<Content>>);

#[derive(Debug)]
struct Content {
    name: String,
    side: Side,
}

#[derive(Debug)]
enum Side {
    Writes(BitWriter),
    /// The bytes and the bit that is read next.
    Reads(Vec<u8>, usize),
}

impl PartialEq for Message {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Message {
    /// A new one with this name, to be written.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self::with(name.to_owned(), Side::Writes(BitWriter::new()))
    }

    /// One that has come.
    #[must_use]
    pub fn come(message: &ScriptMessage) -> Self {
        Self::with(
            message.name.clone(),
            Side::Reads(message.body().to_vec(), 0),
        )
    }

    fn with(name: String, side: Side) -> Self {
        Self(Arc::new(Mutex::new(Content { name, side })))
    }

    fn content(&self) -> MutexGuard<'_, Content> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes into it; `None` if it is one to be read.
    pub fn write<R>(&self, act: impl FnOnce(&mut BitWriter) -> R) -> Option<R> {
        match &mut self.content().side {
            Side::Writes(w) => Some(act(w)),
            Side::Reads(..) => None,
        }
    }

    /// Reads from it; `None` if it is one to be written.
    pub fn read<R>(&self, act: impl FnOnce(&mut BitReader<'_>) -> R) -> Option<R> {
        match &mut self.content().side {
            Side::Reads(bytes, at) => {
                let mut r = BitReader::new(bytes);
                r.set_bit_position(*at);
                let result = act(&mut r);
                *at = r.bit_position();
                Some(result)
            }
            Side::Writes(_) => None,
        }
    }

    /// How many bits it has, and at which it stands.
    #[must_use]
    pub fn bits(&self) -> (usize, usize) {
        match &self.content().side {
            Side::Writes(w) => (w.len_bits(), w.bit_position()),
            Side::Reads(bytes, at) => (bytes.len() * 8, *at),
        }
    }

    /// Its name and what has been written so far. It can be sent more than once.
    #[must_use]
    pub fn sent(&self) -> Option<(String, Vec<u8>)> {
        let content = self.content();
        match &content.side {
            Side::Writes(w) => Some((content.name.clone(), w.clone().finish())),
            Side::Reads(..) => None,
        }
    }
}

/// What the scripts of a machine know of the others.
#[derive(Debug)]
pub struct Network<F> {
    /// By the names they listen to: the last who has begun to listen counts.
    receivers: BTreeMap<String, F>,
    clients: Vec<ScriptClient>,
    me: Option<u8>,
    /// What the session is asked for.
    pub wishes: ScriptWishes,
}

impl<F> Default for Network<F> {
    fn default() -> Self {
        Self {
            receivers: BTreeMap::new(),
            clients: Vec::new(),
            me: None,
            wishes: ScriptWishes::default(),
        }
    }
}

impl<F: Copy> Network<F> {
    /// Listens to a name; returns who has listened to it before.
    pub fn listen(&mut self, name: &str, function: F) -> Option<F> {
        let before = self.receivers.insert(name.to_owned(), function);
        if before.is_none() {
            self.wishes.listens.push(name.to_owned());
        }
        before
    }

    /// Who listens to a name.
    #[must_use]
    pub fn receiver(&self, name: &str) -> Option<F> {
        self.receivers.get(name).copied()
    }

    /// Sends a message; `false` if it is one that has come.
    pub fn send(&mut self, message: &Message, to: Option<u8>, reliable: bool) -> bool {
        let Some((name, body)) = message.sent() else {
            return false;
        };
        self.wishes.posts.push(ScriptPost {
            name,
            body,
            to,
            reliable,
        });
        true
    }

    /// Takes the news; returns the messages for the scripts.
    pub fn take_news(&mut self, news: ScriptNews) -> Vec<(Option<u8>, ScriptMessage)> {
        self.clients = news.clients;
        self.me = news.me;
        news.messages
    }

    /// Everybody on the server.
    #[must_use]
    pub fn clients(&self) -> &[ScriptClient] {
        &self.clients
    }

    /// One of them.
    #[must_use]
    pub fn client(&self, id: u8) -> Option<&ScriptClient> {
        self.clients.iter().find(|c| c.id == id)
    }

    /// The player of this machine.
    #[must_use]
    pub fn me(&self) -> Option<u8> {
        self.me
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_shared_by_all_who_hold_it() {
        let message = Message::new("a");
        let same = message.clone();
        message.write(|w| w.write_byte(5));
        same.write(|w| w.write_bool(true));
        assert_eq!(message, same);
        assert_eq!(message.bits(), (9, 9));
        assert_eq!(message.sent(), Some(("a".to_owned(), vec![5, 1])));
        assert!(message.read(|r| r.bits_remaining()).is_none());
        assert_ne!(message, Message::new("a"));
    }

    #[test]
    fn the_last_who_listens_counts() {
        let mut network = Network::default();
        assert_eq!(network.listen("a", 1), None);
        assert_eq!(network.listen("a", 2), Some(1));
        assert_eq!(network.receiver("a"), Some(2));
        assert_eq!(network.receiver("b"), None);
        // The session hears of a name once.
        assert_eq!(network.wishes.listens, ["a"]);
        let message = Message::new("a");
        assert!(network.send(&message, Some(3), false));
        assert_eq!(network.wishes.posts[0].to, Some(3));
    }
}
