// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The words the Steam layer is spoken to in: ids, tickets, reasons, what is known of a friend or a
//! server.
//!
//! Rules: `docs/specs/net-steam.md`.

use std::fmt;
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;

/// Barotrauma's number at Steam.
pub const APP_ID: u32 = 602_960;

/// An account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SteamId(pub u64);

impl fmt::Display for SteamId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A lobby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LobbyId(pub u64);

/// The player who uses this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Me {
    /// Their account.
    pub id: SteamId,
    /// Their name at Steam.
    pub name: String,
}

/// The server a ticket is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketFor {
    /// One with an address.
    Address(SocketAddr),
    /// One of a player, over the relay.
    Player(SteamId),
}

/// A ticket as the library has made it. Its bytes are a secret between the player and the server:
/// they are never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    /// By which it is cancelled.
    pub handle: u32,
    /// What the server gets, unchanged.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ticket({} bytes)", self.bytes.len())
    }
}

/// Who somebody is, by Steam's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proof {
    /// Their account.
    pub id: SteamId,
    /// The account that owns the copy they play with; mostly the same.
    pub owner: SteamId,
}

/// Why somebody's ticket does not let them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The ticket is not valid.
    Ticket,
    /// They do not own a DLC the server uses.
    Licence,
}

/// Whether a player owns something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Licence {
    /// They do.
    Owned,
    /// They do not.
    NotOwned,
    /// Steam does not say: the player's ticket has not been checked.
    Unknown,
}

/// Why a connection has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// The other side has closed it.
    Closed,
    /// Nothing has been heard for too long.
    TimedOut,
    /// Steam cannot make or keep it.
    Failed,
    /// Something else.
    Unknown,
}

impl CloseReason {
    /// From Steam's number (`net-steam.md` §5).
    #[must_use]
    pub fn from_code(code: i32) -> Self {
        match code {
            1000 => Self::Closed,
            4001 | 5003 => Self::TimedOut,
            3001..=3006 | 4002 | 4003 | 4006 | 4007 | 5002 | 5005 | 5006 | 5008..=5010 => {
                Self::Failed
            }
            _ => Self::Unknown,
        }
    }
}

/// A connection, by the library's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LinkId(pub u32);

/// How a connection has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkChange {
    /// Somebody wants to connect; to be accepted or closed.
    Wanted,
    /// It stands.
    Open,
    /// It has ended.
    Closed(CloseReason),
}

/// A server in Steam's list of internet servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedServer {
    /// Where players connect to.
    pub address: SocketAddrV4,
    /// The port its values are asked for at.
    pub query_port: u16,
    /// Its name.
    pub name: String,
    /// It asks for a password.
    pub password: bool,
    /// How many players are on it.
    pub players: i32,
    /// How many fit in.
    pub max_players: i32,
    /// It has answered.
    pub responded: bool,
}

/// What a friend does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friend {
    /// Their account.
    pub id: SteamId,
    /// Their name.
    pub name: String,
    /// They are logged on.
    pub online: bool,
    /// They play something.
    pub playing: Playing,
    /// What they say they do, in their language.
    pub status: String,
    /// The name of the server they are on.
    pub server: String,
    /// The line that joins them there.
    pub connect: String,
}

/// What a friend plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playing {
    /// Nothing.
    Nothing,
    /// This game.
    ThisGame,
    /// Another one.
    SomethingElse,
}

/// An item of the Workshop.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkshopItem {
    /// Its number.
    pub id: u64,
    /// Its title.
    pub title: String,
    /// What its maker says of it, with Steam's marks for looks.
    pub description: String,
    /// When it was changed last, in seconds since 1970.
    pub updated: u32,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its size in bytes.
    pub size: u64,
    /// Votes for and against it.
    pub votes: (u32, u32),
    /// The address of its picture.
    pub preview: String,
    /// How many players are subscribed to it.
    pub subscribers: u64,
}

/// Some items and how many there are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemPage {
    /// The items.
    pub items: Vec<WorkshopItem>,
    /// How many the whole search has.
    pub total: u32,
}

/// What Steam has of an item on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemState {
    /// The item.
    pub item: u64,
    /// The player is subscribed to it.
    pub subscribed: bool,
    /// There is a newer version.
    pub outdated: bool,
    /// It is being downloaded: bytes so far and all of them, 0 while unknown.
    pub progress: Option<(u64, u64)>,
    /// Where it is, once it is complete.
    pub folder: Option<PathBuf>,
}

/// How a dedicated server starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerStart {
    /// The port players connect to.
    pub port: u16,
    /// The port its values are asked for at.
    pub query_port: u16,
    /// It is in the public list.
    pub public: bool,
}

/// What a dedicated server tells in fields of Steam's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerFields {
    /// Its name.
    pub name: String,
    /// The map: the submarine.
    pub map: String,
    /// How many players fit in.
    pub max_players: i32,
    /// It asks for a password.
    pub password: bool,
}

/// The achievements of the game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Achievements {
    /// The names of those the player has.
    pub held: Vec<String>,
    /// The names of the others.
    pub open: Vec<String>,
}

/// How Steam keeps a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    /// Without a fraction.
    Whole,
    /// With one.
    Fraction,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steams_numbers_become_reasons() {
        assert_eq!(CloseReason::from_code(1000), CloseReason::Closed);
        for code in [4001, 5003] {
            assert_eq!(CloseReason::from_code(code), CloseReason::TimedOut);
        }
        for code in [
            3001, 3006, 4002, 4003, 4006, 4007, 5002, 5005, 5006, 5008, 5010,
        ] {
            assert_eq!(CloseReason::from_code(code), CloseReason::Failed, "{code}");
        }
        for code in [0, 1001, 2000, 3007, 4004, 5001, 5004, 5007, 9999] {
            assert_eq!(CloseReason::from_code(code), CloseReason::Unknown, "{code}");
        }
    }

    #[test]
    fn a_ticket_is_not_printed() {
        let ticket = Ticket {
            handle: 7,
            bytes: vec![201, 202, 203],
        };
        assert_eq!(format!("{ticket:?}"), "Ticket(3 bytes)");
    }
}
