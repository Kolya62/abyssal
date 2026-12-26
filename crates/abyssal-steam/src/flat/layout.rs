// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The bytes Steam's structs are made of.
//!
//! Rules: `docs/specs/net-steam.md` §11. Everything a library hands over is copied as bytes and read
//! here by hand, and what it gets is written by hand: no layout depends on the compiler, and both
//! packings can be tested on any machine. No `unsafe` here.

use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};

use crate::backend::Event;
use crate::types::{
    CloseReason, LinkChange, LinkId, ListedServer, LobbyId, SteamId, TicketFor, WorkshopItem,
};

/// The greatest alignment within structs that Steam's headers ask for on this platform.
pub(super) const PACK: usize = if cfg!(target_os = "windows") { 8 } else { 4 };

/// The size of a network identity.
pub(super) const IDENTITY: usize = 136;
/// The size of an entry of the server list.
pub(super) const SERVER_ITEM: usize = 372;
/// The size of what a friend plays.
pub(super) const FRIEND_GAME: usize = 24;

/// Room for an item of the Workshop, more than any version of the struct has.
pub(super) const ITEM: usize = 16 * 1024;

/// Numbers of callbacks.
pub(super) mod callback {
    pub const SERVERS_CONNECTED: i32 = 101;
    pub const SERVERS_DISCONNECTED: i32 = 103;
    pub const TICKET_CHECKED: i32 = 143;
    pub const JOIN_LOBBY: i32 = 333;
    pub const JOIN_LINE: i32 = 337;
    pub const FRIEND_MESSAGE: i32 = 343;
    pub const LOBBY_ENTERED: i32 = 504;
    pub const LOBBY_LIST: i32 = 510;
    pub const LOBBY_CREATED: i32 = 513;
    pub const CALL_COMPLETED: i32 = 703;
    pub const LINK_CHANGED: i32 = 1221;
    pub const SUBSCRIBED: i32 = 1313;
    pub const UNSUBSCRIBED: i32 = 1315;
    pub const ITEMS_FOUND: i32 = 3401;
}

/// Reads a struct field by field, each at its place.
#[derive(Debug, Clone)]
pub(super) struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
    pack: usize,
}

impl<'a> Fields<'a> {
    pub fn new(bytes: &'a [u8], pack: usize) -> Self {
        Self { bytes, at: 0, pack }
    }

    /// Goes on at the next place that suits something of `size` bytes.
    fn align(&mut self, size: usize) {
        self.at = self.at.next_multiple_of(size.min(self.pack));
    }

    /// Bytes that are not aligned.
    pub fn raw(&mut self, count: usize) -> Option<&'a [u8]> {
        let part = self.bytes.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(part)
    }

    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.align(N);
        self.raw(N)?.try_into().ok()
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.number().map(u8::from_ne_bytes)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.number().map(u16::from_ne_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.number().map(u32::from_ne_bytes)
    }

    pub fn i32(&mut self) -> Option<i32> {
        self.number().map(i32::from_ne_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.number().map(u64::from_ne_bytes)
    }

    /// An id: Steam's headers never align it.
    pub fn id(&mut self) -> Option<u64> {
        self.raw(8)?.try_into().ok().map(u64::from_ne_bytes)
    }

    /// A text of a fixed size that ends with a zero.
    pub fn text(&mut self, size: usize) -> Option<String> {
        self.raw(size).map(text)
    }
}

/// The text before the first zero.
pub(super) fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// A callback that this layer cares about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Callback {
    /// Steam's servers are there or not.
    Connected(bool),
    /// Something for the thread above.
    Event(Event),
    /// How many lobbies have been found; they are asked for by number.
    LobbyList(u32),
    /// A search of the Workshop is done: which, how many items it has given and how many there are.
    ItemsFound { search: u64, count: u32, total: u32 },
    /// A friend has written something.
    FriendMessage { friend: SteamId, message: i32 },
    /// The result of a call is there: which call, and the kind and size of the result.
    Call { call: u64, kind: i32, size: u32 },
}

/// Reads a callback. `None` for those that do not matter and for broken ones.
pub(super) fn callback(kind: i32, bytes: &[u8], pack: usize) -> Option<Callback> {
    let mut f = Fields::new(bytes, pack);
    Some(match kind {
        callback::SERVERS_CONNECTED => Callback::Connected(true),
        callback::SERVERS_DISCONNECTED => Callback::Connected(false),
        callback::TICKET_CHECKED => {
            let player = SteamId(f.id()?);
            let valid = f.i32()? == 0;
            let owner = SteamId(f.id()?);
            Callback::Event(Event::Checked {
                player,
                owner,
                valid,
            })
        }
        callback::JOIN_LOBBY => Callback::Event(Event::JoinLobby(LobbyId(f.id()?))),
        callback::JOIN_LINE => {
            f.id()?;
            Callback::Event(Event::JoinLine(f.text(256)?))
        }
        callback::FRIEND_MESSAGE => Callback::FriendMessage {
            friend: SteamId(f.id()?),
            message: f.i32()?,
        },
        callback::LOBBY_ENTERED => {
            let lobby = LobbyId(f.u64()?);
            f.u32()?;
            f.byte()?;
            let inside = f.u32()? == 1;
            Callback::Event(Event::LobbyEntered { lobby, inside })
        }
        callback::LOBBY_LIST => Callback::LobbyList(f.u32()?),
        callback::LOBBY_CREATED => {
            let made = f.i32()? == 1;
            let lobby = LobbyId(f.u64()?);
            Callback::Event(Event::LobbyCreated(made.then_some(lobby)))
        }
        callback::CALL_COMPLETED => Callback::Call {
            call: f.u64()?,
            kind: f.i32()?,
            size: f.u32()?,
        },
        callback::LINK_CHANGED => link_changed(&mut f)?,
        callback::ITEMS_FOUND => {
            let search = f.u64()?;
            let good = f.i32()? == 1;
            let count = f.u32()?;
            Callback::ItemsFound {
                search,
                count: if good { count } else { 0 },
                total: f.u32()?,
            }
        }
        _ => return None,
    })
}

fn link_changed(f: &mut Fields<'_>) -> Option<Callback> {
    let link = LinkId(f.u32()?);
    // The connection's description begins with the identity, which is not aligned, but holds a
    // number of 8 bytes further on.
    f.align(8);
    let player = identity_player(f.raw(IDENTITY)?);
    let _user_data = f.u64()?;
    let listener = f.u32()?;
    let _address = f.raw(18)?;
    f.u16()?;
    let (_pop, _relay) = (f.u32()?, f.u32()?);
    let state = f.i32()?;
    let code = f.i32()?;
    let change = match state {
        // Connecting: only those of others are news.
        1 if listener != 0 => LinkChange::Wanted,
        3 => LinkChange::Open,
        4 | 5 => LinkChange::Closed(CloseReason::from_code(code)),
        _ => return None,
    };
    // Without an account nobody can be on the relay.
    let player = player.unwrap_or(SteamId(0));
    Some(Callback::Event(Event::Link {
        link,
        player,
        change,
    }))
}

/// Reads an item of the Workshop. Its picture and its subscribers come from elsewhere.
pub(super) fn workshop_item(bytes: &[u8], pack: usize) -> Option<WorkshopItem> {
    let mut f = Fields::new(bytes, pack);
    let id = f.u64()?;
    if f.i32()? != 1 {
        return None;
    }
    let (_kind, _maker_app, _app) = (f.i32()?, f.u32()?, f.u32()?);
    let title = f.text(129)?;
    let description = f.text(8000)?;
    let _owner = f.u64()?;
    let (_made, updated, _added) = (f.u32()?, f.u32()?, f.u32()?);
    let _visibility = f.i32()?;
    let banned = f.byte()? != 0;
    f.raw(2)?;
    let tags = f.text(1025)?;
    let (_file, _preview) = (f.u64()?, f.u64()?);
    f.raw(260)?;
    let size = f.i32()?;
    f.i32()?;
    f.raw(256)?;
    let votes = (f.u32()?, f.u32()?);
    let (_score, _children) = (f.u32()?, f.u32()?);
    let whole = f.u64()?;
    let some = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    (!banned).then(|| WorkshopItem {
        id,
        title,
        description,
        updated,
        tags: tags.split(',').filter_map(some).collect(),
        size: whole.max(u64::try_from(size).unwrap_or(0)),
        votes,
        ..WorkshopItem::default()
    })
}

/// The account of an identity, if it is one.
pub(super) fn identity_player(identity: &[u8]) -> Option<SteamId> {
    let mut f = Fields::new(identity, 1);
    let (kind, _size, id) = (f.i32()?, f.i32()?, f.id()?);
    (kind == 16).then_some(SteamId(id))
}

/// The network identity of a server.
pub(super) fn identity(server: TicketFor) -> [u8; IDENTITY] {
    let mut out = [0; IDENTITY];
    let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
    match server {
        TicketFor::Player(id) => {
            put(0, &16i32.to_ne_bytes());
            put(4, &8i32.to_ne_bytes());
            put(8, &id.0.to_ne_bytes());
        }
        TicketFor::Address(address) => {
            put(0, &1i32.to_ne_bytes());
            put(4, &18i32.to_ne_bytes());
            put(8, &address_bytes(address));
        }
    }
    out
}

/// An address as Steam keeps it: always one of version 6, then the port.
fn address_bytes(address: SocketAddr) -> [u8; 18] {
    let ip = match address.ip() {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    let mut out = [0; 18];
    out[..16].copy_from_slice(&ip.octets());
    out[16..].copy_from_slice(&address.port().to_ne_bytes());
    out
}

/// An entry of the server list.
pub(super) fn listed_server(bytes: &[u8]) -> Option<ListedServer> {
    // This one is packed to 4 bytes everywhere.
    let mut f = Fields::new(bytes, 4);
    let (port, query_port, ip) = (f.u16()?, f.u16()?, f.u32()?);
    let _ping = f.i32()?;
    let responded = f.byte()? != 0;
    f.byte()?;
    let (_folder, _map, _game) = (f.raw(32)?, f.raw(32)?, f.raw(64)?);
    let _app = f.u32()?;
    let (players, max_players, _bots) = (f.i32()?, f.i32()?, f.i32()?);
    let password = f.byte()? != 0;
    f.byte()?;
    let (_played, _version) = (f.u32()?, f.i32()?);
    let name = f.text(64)?;
    Some(ListedServer {
        address: SocketAddrV4::new(Ipv4Addr::from(ip), port),
        query_port,
        name,
        password,
        players,
        max_players,
        responded,
    })
}

/// The app a friend plays.
pub(super) fn friend_app(bytes: &[u8; FRIEND_GAME]) -> Option<u32> {
    let game = Fields::new(bytes, 1).id()?;
    // The lower three bytes are the app, the rest mods and the like.
    Some((game & 0xFF_FFFF) as u32)
}

/// A text for the library. A zero within it would end it, so it is left out.
pub(super) fn c_text(text: &str) -> std::ffi::CString {
    let bytes: Vec<u8> = text.bytes().filter(|b| *b != 0).collect();
    // There is none left; an empty text is what a mistake here would come to.
    std::ffi::CString::new(bytes).unwrap_or_default()
}

/// The text of the library, copied.
pub(super) fn own_text(text: &CStr) -> String {
    text.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
