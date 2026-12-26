// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the Steam layer needs of a library.
//!
//! Rules: `docs/specs/net-steam.md` §11. One thread calls a backend, and only that one. Whatever a
//! backend cannot do it says so ([`SteamError::Unsupported`]) or answers with nothing; it never
//! panics.

use std::collections::HashMap;
use std::fmt::Debug;
use std::net::SocketAddrV4;

use crate::types::{
    Achievements, Friend, ItemPage, ItemState, Licence, LinkChange, LinkId, ListedServer, LobbyId,
    Me, NumberKind, ServerFields, SteamId, Ticket, TicketFor,
};
use crate::{SteamError, SteamResult};

/// Something that has happened at Steam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The ticket of a player has been checked.
    Checked {
        /// The player.
        player: SteamId,
        /// Who owns their copy.
        owner: SteamId,
        /// It is valid.
        valid: bool,
    },
    /// A connection has changed.
    Link {
        /// Which.
        link: LinkId,
        /// Who is at the other end.
        player: SteamId,
        /// How.
        change: LinkChange,
    },
    /// The lobby that was asked for, unless it could not be made.
    LobbyCreated(Option<LobbyId>),
    /// A lobby has been entered, or not.
    LobbyEntered {
        /// Which.
        lobby: LobbyId,
        /// The player is in it.
        inside: bool,
    },
    /// The lobbies that were asked for.
    Lobbies(Vec<LobbyId>),
    /// A server of the internet list has answered or not.
    Server(ListedServer),
    /// The internet list is complete.
    ServersDone,
    /// What a server says about itself; nothing if it does not answer.
    ServerValues {
        /// The address its values were asked for at.
        server: SocketAddrV4,
        /// The values.
        values: Option<HashMap<String, String>>,
    },
    /// The items of the Workshop that were asked for, unless Steam did not answer.
    Items(Option<ItemPage>),
    /// The player wants to join a friend by this line.
    JoinLine(String),
    /// The player wants to join a friend's lobby.
    JoinLobby(LobbyId),
    /// A friend invites the player with this line.
    Invited {
        /// Who.
        friend: SteamId,
        /// To what.
        line: String,
    },
}

fn no<T>(what: &str) -> SteamResult<T> {
    Err(SteamError::Unsupported(what.to_owned()))
}

/// A Steam library, or what stands in for one in tests.
pub trait Backend: Debug {
    /// The player, while Steam is connected. A dedicated server has none.
    fn me(&self) -> Option<Me> {
        None
    }

    /// Reads what has happened.
    fn events(&mut self) -> Vec<Event>;

    // ---- tickets ----

    /// Makes a ticket for a server.
    fn ticket(&mut self, _server: TicketFor) -> SteamResult<Ticket> {
        no("tickets")
    }

    /// Takes a ticket back.
    fn cancel_ticket(&mut self, _handle: u32) {}

    /// Starts checking a player's ticket; the answer is an [`Event::Checked`].
    fn begin_check(&mut self, _player: SteamId, _ticket: &[u8]) -> SteamResult<()> {
        no("checking tickets")
    }

    /// The player is gone.
    fn end_check(&mut self, _player: SteamId) {}

    /// Whether a player whose ticket has been checked owns an app.
    fn licence(&mut self, _player: SteamId, _app: u32) -> Licence {
        Licence::Unknown
    }

    // ---- connections ----

    /// Lets others connect to this player.
    fn listen(&mut self) -> SteamResult<()> {
        no("relay connections")
    }

    /// Lets nobody connect any more.
    fn stop_listening(&mut self) {}

    /// Connects to a player.
    fn connect(&mut self, _player: SteamId) -> SteamResult<LinkId> {
        no("relay connections")
    }

    /// Accepts a connection.
    fn accept(&mut self, _link: LinkId) -> bool {
        false
    }

    /// Ends a connection, or forgets one that has ended. What has been sent reliably still arrives.
    fn close(&mut self, _link: LinkId) {}

    /// Sends a message. False if the library does not take it.
    fn send(&mut self, _link: LinkId, _bytes: &[u8], _reliable: bool) -> bool {
        false
    }

    /// The messages that have arrived.
    fn receive(&mut self) -> Vec<(LinkId, Vec<u8>)> {
        Vec::new()
    }

    // ---- lobbies ----

    /// Makes a lobby; the answer is an [`Event::LobbyCreated`].
    fn create_lobby(&mut self, _members: i32) -> SteamResult<()> {
        no("lobbies")
    }

    /// Who may see a lobby of this player: everybody or only friends.
    fn show_lobby(&mut self, _lobby: LobbyId, _public: bool) {}

    /// Writes a value into this player's lobby.
    fn set_lobby_value(&mut self, _lobby: LobbyId, _key: &str, _value: &str) {}

    /// Reads a value of a lobby; empty if it has none.
    fn lobby_value(&mut self, _lobby: LobbyId, _key: &str) -> String {
        String::new()
    }

    /// The player at the head of a lobby the player is in.
    fn lobby_owner(&mut self, _lobby: LobbyId) -> Option<SteamId> {
        None
    }

    /// Enters a lobby; the answer is an [`Event::LobbyEntered`].
    fn join_lobby(&mut self, _lobby: LobbyId) -> SteamResult<()> {
        no("lobbies")
    }

    /// Leaves a lobby.
    fn leave_lobby(&mut self, _lobby: LobbyId) {}

    /// Looks for lobbies, except those whose `lobbyowner` is one of `seen`; the answer is an
    /// [`Event::Lobbies`].
    fn find_lobbies(&mut self, _seen: &[String]) -> SteamResult<()> {
        no("lobbies")
    }

    // ---- servers ----

    /// Asks for the internet servers; the answers are [`Event::Server`] and [`Event::ServersDone`].
    fn find_servers(&mut self) -> SteamResult<()> {
        no("the list of servers")
    }

    /// Ends the search.
    fn stop_finding_servers(&mut self) {}

    /// Asks a server for its values; the answer is an [`Event::ServerValues`].
    fn server_values(&mut self, _server: SocketAddrV4) -> SteamResult<()> {
        no("the values of servers")
    }

    /// Where this machine is on the relay network, once that is measured.
    fn ping_location(&mut self) -> Option<String> {
        None
    }

    /// The estimated time to such a place and back, in milliseconds.
    fn ping_to(&mut self, _location: &str) -> Option<u32> {
        None
    }

    // ---- friends ----

    /// The player's friends.
    fn friends(&mut self) -> Vec<Friend> {
        Vec::new()
    }

    /// Lets invitations of friends come as [`Event::Invited`].
    fn hear_invitations(&mut self) {}

    /// What friends see of the player; replaces what they saw before.
    fn set_presence(&mut self, _values: &[(String, String)]) {}

    /// Invites a friend with a line that joins the player's server.
    fn invite(&mut self, _friend: SteamId, _line: &str) -> bool {
        false
    }

    // ---- the Workshop ----

    /// Asks for a page of items, the popular ones or those that suit a text; the answer is an
    /// [`Event::Items`].
    fn find_items(&mut self, _words: &str, _page: u32) -> SteamResult<()> {
        no("the Workshop")
    }

    /// What Steam has of some items here.
    fn item_states(&mut self, _items: &[u64]) -> Vec<ItemState> {
        Vec::new()
    }

    /// Subscribes the player to an item, or ends that.
    fn subscribe(&mut self, _item: u64, _on: bool) -> SteamResult<()> {
        no("the Workshop")
    }

    /// Has an item downloaded, or a newer version of it.
    fn download_item(&mut self, _item: u64) -> bool {
        false
    }

    // ---- expansions ----

    /// Whether the player has an app, if the library can say. Asks only, and changes nothing.
    fn owns(&mut self, _app: u32) -> Option<bool> {
        None
    }

    // ---- achievements and numbers ----

    /// Gives the player an achievement; false if they have it already. It is Steam's only after
    /// [`Backend::store_numbers`].
    fn achieve(&mut self, _name: &str) -> SteamResult<bool> {
        no("achievements")
    }

    /// Adds to a number Steam keeps of the player.
    fn add_to_number(&mut self, _name: &str, _amount: f32) -> SteamResult<()> {
        no("numbers")
    }

    /// Sends new achievements and numbers to Steam.
    fn store_numbers(&mut self) -> bool {
        false
    }

    /// The achievements there are. Changes nothing.
    fn achievements(&mut self) -> Option<Achievements> {
        None
    }

    /// How a number is kept, if it is known. Changes nothing.
    fn number_kind(&mut self, _name: &str) -> Option<NumberKind> {
        None
    }

    // ---- a dedicated server ----

    /// Tells the list of servers about this one.
    fn publish(&mut self, _fields: &ServerFields, _values: &[(String, String)]) -> SteamResult<()> {
        no("publishing a server")
    }
}
