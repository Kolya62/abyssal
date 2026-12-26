// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a session and the scripts of mods tell each other.
//!
//! Rules: `docs/specs/lua-mods.md` §9. The network does not know who runs scripts or in which
//! language: whoever does implements [`RoundScripts`] for a server, and calls
//! [`crate::client_session::ClientSession::script_news`] on a client.

use abyssal_sim::EntityId;
use abyssal_sim::sim::Simulation;

use crate::chat::ChatMessageType;
use crate::script_messages::ScriptMessage;

/// A player as scripts see them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptClient {
    /// The number of their session.
    pub id: u8,
    /// Their name.
    pub name: String,
    /// The character they play.
    pub character: Option<EntityId>,
    /// What they may do ([`crate::client_session::permission`]).
    pub rights: u32,
    /// They run the server.
    pub owner: bool,
    /// They are in the round.
    pub in_game: bool,
    /// They only watch.
    pub spectates: bool,
    /// The way there and back in milliseconds.
    pub ping: u16,
}

/// What has happened since the last time.
#[derive(Debug, Clone, Default)]
pub struct ScriptNews {
    /// Everybody on the server.
    pub clients: Vec<ScriptClient>,
    /// Which of them this machine is; `None` on a server.
    pub me: Option<u8>,
    /// Messages of scripts, and on a server the client each is from.
    pub messages: Vec<(Option<u8>, ScriptMessage)>,
}

/// A message a script sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptPost {
    /// Its name.
    pub name: String,
    /// What the script has written.
    pub body: Vec<u8>,
    /// On a server the client who gets it; `None`: all of them.
    pub to: Option<u8>,
    /// It is sent again until it has come.
    pub reliable: bool,
}

/// A line of chat a script of a server writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLine {
    /// Who seems to say it; empty for the server itself.
    pub sender: String,
    /// The text.
    pub text: String,
    /// In which form it is shown.
    pub kind: ChatMessageType,
    /// Its colour, if it is not that of its kind.
    pub color: Option<[u8; 4]>,
    /// Who gets it; `None`: all.
    pub to: Option<u8>,
}

/// What scripts want of the session.
#[derive(Debug, Clone, Default)]
pub struct ScriptWishes {
    /// Names they have begun to listen to.
    pub listens: Vec<String>,
    /// Messages for the other side, in order.
    pub posts: Vec<ScriptPost>,
    /// Chat; only of a server.
    pub lines: Vec<ScriptLine>,
    /// Clients who get another character, or none; only of a server.
    pub control: Vec<(u8, Option<EntityId>)>,
    /// Console commands for the server; only of a client.
    pub commands: Vec<String>,
}

/// Runs the scripts of mods in the rounds of a server.
pub trait RoundScripts: std::fmt::Debug + Send + Sync {
    /// A round has been built and begins.
    fn start(&self, sim: &mut Simulation);
    /// A tick of the simulation is over.
    fn tick(&self, sim: &mut Simulation, seconds: f32);
    /// Tells the scripts what has happened and returns what they want.
    fn exchange(&self, sim: &mut Simulation, news: ScriptNews) -> ScriptWishes;
    /// What they have written since the last time.
    fn lines(&self, sim: &mut Simulation) -> Vec<String>;
    /// The round is over.
    fn end(&self, sim: &mut Simulation);
}
