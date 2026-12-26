// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Steam's library through its flat C interface.
//!
//! Rules: `docs/specs/net-steam.md` §11. This folder is the only place in the crate with `unsafe`
//! (`AGENTS.md` §3). Every part of the interface is a small module of its own that is off when the
//! library does not have it; the bytes of structs are the business of [`layout`], which is safe.
//!
//! **UNVERIFIED**: nothing here has run against a real library yet (`net-steam.md` §12).

#![allow(unsafe_code)]

mod apps;
mod friends;
mod game_server;
mod layout;
mod lobbies;
mod servers;
mod sockets;
mod stats;
mod symbols;
mod user;
mod workshop;

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::net::SocketAddrV4;

use apps::Apps;
use friends::Friends;
use game_server::GameServer;
use layout::{Callback, PACK, callback};
use lobbies::Lobbies;
use servers::Servers;
use sockets::Sockets;
use stats::Stats;
use symbols::{Loaded, functions};
use user::User;
use workshop::Workshop;

use crate::backend::{Backend, Event};
use crate::discovery::SteamLibrary;
use crate::types::{
    APP_ID, Achievements, Friend, ItemState, Licence, LinkId, LobbyId, Me, NumberKind,
    ServerFields, ServerStart, SteamId, Ticket, TicketFor,
};
use crate::{SteamError, SteamResult};

/// The size of the text in which the library explains a failure.
const ERROR_TEXT: usize = 1024;

functions! {
    /// Starting, ending and reading callbacks.
    struct Core {
        start = "SteamAPI_InitFlat": fn(*mut c_char) -> i32;
        shut_down = "SteamAPI_Shutdown": fn();
        client_pipe = "SteamAPI_GetHSteamPipe": fn() -> i32;
        by_hand = "SteamAPI_ManualDispatch_Init": fn();
        run = "SteamAPI_ManualDispatch_RunFrame": fn(i32);
        next = "SteamAPI_ManualDispatch_GetNextCallback": fn(i32, *mut Message) -> u8;
        free = "SteamAPI_ManualDispatch_FreeLastCallback": fn(i32);
        result = "SteamAPI_ManualDispatch_GetAPICallResult":
            fn(i32, u64, *mut c_void, i32, i32, *mut u8) -> u8;
    }
}

functions! {
    /// Starting and ending as a dedicated server.
    struct ServerCore {
        start = "SteamInternal_GameServer_Init_V2":
            fn(u32, u16, u16, i32, *const c_char, *const c_char, *mut c_char) -> i32;
        shut_down = "SteamGameServer_Shutdown": fn();
        pipe = "SteamGameServer_GetHSteamPipe": fn() -> i32;
    }
}

/// A callback as the library hands it over.
#[repr(C)]
#[derive(Debug)]
struct Message {
    user: i32,
    kind: i32,
    data: *const u8,
    size: i32,
}

/// As what the library runs.
#[derive(Debug, Clone, Copy)]
enum Role {
    Player,
    /// And whether it is in the public list.
    Server(ServerCore, bool),
}

/// A part of the interface, or why it is off.
type Part<T> = SteamResult<T>;

fn part<T>(part: &mut Part<T>) -> SteamResult<&mut T> {
    part.as_mut()
        .map_err(|e| SteamError::Unsupported(e.to_string()))
}

/// The library of an install, started.
#[derive(Debug)]
pub struct Library {
    core: Core,
    role: Role,
    pipe: i32,
    connected: bool,
    user: Part<User>,
    friends: Part<Friends>,
    lobbies: Part<Lobbies>,
    servers: Part<Servers>,
    sockets: Part<Sockets>,
    game_server: Part<GameServer>,
    workshop: Part<Workshop>,
    stats: Part<Stats>,
    apps: Part<Apps>,
    /// Calls whose results are awaited.
    calls: HashMap<u64, i32>,
}

/// Whether nobody else can read the environment while it is changed.
fn alone() -> bool {
    if cfg!(target_os = "windows") {
        // There the system guards it.
        return true;
    }
    let threads = std::fs::read_dir("/proc/self/task");
    threads.is_ok_and(|t| t.count() == 1)
}

/// Tells the library which game this is, for the case that Steam has not started the program. The
/// library looks for it in the environment. To be called first of all: with a second thread nothing
/// is changed. False if the library will not know.
pub fn announce_game() -> bool {
    let names = ["SteamAppId", "SteamGameId"];
    if names.iter().all(|name| std::env::var_os(name).is_some()) {
        return true;
    }
    if !alone() {
        return false;
    }
    for name in names {
        // SAFETY: this is the only thread of the program, or the system guards the environment.
        unsafe { std::env::set_var(name, APP_ID.to_string()) };
    }
    true
}

/// The names of all functions this layer looks for that a library does not have. For checks: the
/// library is loaded but not started.
pub fn missing_functions(library: &SteamLibrary) -> SteamResult<Vec<String>> {
    let loaded = Loaded::open(&library.path)?;
    let found = [
        Core::find(loaded).err(),
        ServerCore::find(loaded).err(),
        user::missing(loaded),
        friends::missing(loaded),
        lobbies::missing(loaded),
        servers::missing(loaded),
        sockets::missing(loaded),
        game_server::missing(loaded),
        workshop::missing(loaded),
        stats::missing(loaded),
        apps::missing(loaded),
    ];
    Ok(found.into_iter().flatten().map(|e| e.to_string()).collect())
}

fn failed(code: i32, text: &[u8]) -> SteamError {
    SteamError::InitFailed(match (code, layout::text(text)) {
        (code, text) if text.is_empty() => format!("number {code}"),
        (_, text) => text,
    })
}

impl Library {
    /// Loads a library and starts it for the player who is logged on to Steam.
    pub fn player(library: &SteamLibrary) -> SteamResult<Self> {
        let loaded = Loaded::open(&library.path)?;
        let core = Core::find(loaded)?;
        let mut why = [0u8; ERROR_TEXT];
        // SAFETY: the library writes at most 1024 bytes of explanation.
        let code = unsafe { (core.start)(why.as_mut_ptr().cast()) };
        if code != 0 {
            return Err(failed(code, &why));
        }
        // SAFETY: the library has been started; both functions take and need nothing more.
        let pipe = unsafe {
            (core.by_hand)();
            (core.client_pipe)()
        };
        let user = User::player(loaded);
        let library = Self {
            core,
            role: Role::Player,
            pipe,
            connected: user.as_ref().is_ok_and(User::logged_on),
            user,
            friends: Friends::open(loaded),
            lobbies: Lobbies::open(loaded),
            servers: Servers::open(loaded),
            sockets: Sockets::open(loaded),
            game_server: Err(SteamError::Unsupported("this is no server".to_owned())),
            workshop: Workshop::open(loaded),
            stats: Stats::open(loaded),
            apps: Apps::open(loaded),
            calls: HashMap::new(),
        };
        library.say_what_is_off();
        Ok(library)
    }

    /// Loads a library and starts it for a dedicated server. A public one appears in Steam's list
    /// once it has published itself.
    pub fn server(library: &SteamLibrary, start: &ServerStart, version: &str) -> SteamResult<Self> {
        let loaded = Loaded::open(&library.path)?;
        let core = Core::find(loaded)?;
        let server_core = ServerCore::find(loaded)?;
        let mut why = [0u8; ERROR_TEXT];
        let version = layout::c_text(version);
        // The versions of the interfaces below, each ending with a zero, and another at the end.
        let interfaces = b"SteamGameServer015\0SteamNetworkingUtils004\0\0";
        let query_port = if start.public { start.query_port } else { 0 };
        let mode = if start.public { 2 } else { 1 };
        // SAFETY: the texts end with zeros and live through the call; the library writes at most
        // 1024 bytes of explanation.
        let code = unsafe {
            (server_core.start)(
                0,
                start.port,
                query_port,
                mode,
                version.as_ptr(),
                interfaces.as_ptr().cast(),
                why.as_mut_ptr().cast(),
            )
        };
        if code != 0 {
            return Err(failed(code, &why));
        }
        // SAFETY: the library has been started; both functions take and need nothing more.
        let pipe = unsafe {
            (core.by_hand)();
            (server_core.pipe)()
        };
        let off = || SteamError::Unsupported("this is a dedicated server".to_owned());
        Ok(Self {
            core,
            role: Role::Server(server_core, start.public),
            pipe,
            connected: false,
            user: User::server(loaded),
            friends: Err(off()),
            lobbies: Err(off()),
            servers: Err(off()),
            sockets: Err(off()),
            game_server: GameServer::open(loaded),
            workshop: Err(off()),
            stats: Err(off()),
            apps: Err(off()),
            calls: HashMap::new(),
        })
    }

    fn say_what_is_off(&self) {
        let parts = [
            ("account", self.user.as_ref().err()),
            ("friends", self.friends.as_ref().err()),
            ("lobbies", self.lobbies.as_ref().err()),
            ("list of servers", self.servers.as_ref().err()),
            ("connections", self.sockets.as_ref().err()),
            ("Workshop", self.workshop.as_ref().err()),
            ("achievements", self.stats.as_ref().err()),
            ("expansions", self.apps.as_ref().err()),
        ];
        for (name, why) in parts {
            if let Some(why) = why {
                tracing::warn!("Steam without {name}: {why}");
            }
        }
    }

    /// Reads the callbacks that have come.
    fn callbacks(&mut self) -> Vec<Callback> {
        let mut out = Vec::new();
        // SAFETY: the pipe is the one of the started library; the functions are called on the one
        // thread that owns this. The data of a callback are good until it is freed, and are copied
        // before.
        unsafe {
            (self.core.run)(self.pipe);
            let mut message = Message {
                user: 0,
                kind: 0,
                data: std::ptr::null(),
                size: 0,
            };
            while (self.core.next)(self.pipe, &raw mut message) != 0 {
                let size = usize::try_from(message.size).unwrap_or(0);
                let bytes = if message.data.is_null() || size == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(message.data, size).to_vec()
                };
                (self.core.free)(self.pipe);
                out.extend(callback(message.kind, &bytes, PACK));
            }
        }
        out
    }

    /// The result of a call that has been completed.
    fn call_result(&self, call: u64, kind: i32, size: u32) -> Option<Callback> {
        // The greatest result that is asked for has some twenty bytes.
        let mut bytes = vec![0u8; usize::try_from(size).ok().filter(|s| *s <= 4096)?];
        let mut failed = 0u8;
        // SAFETY: the buffer has the size the library has asked for.
        let there = unsafe {
            (self.core.result)(
                self.pipe,
                call,
                bytes.as_mut_ptr().cast(),
                i32::try_from(size).ok()?,
                kind,
                &raw mut failed,
            )
        };
        (there != 0 && failed == 0)
            .then(|| callback(kind, &bytes, PACK))
            .flatten()
    }

    /// What it means that a call has come to nothing.
    fn call_failed(kind: i32) -> Option<Event> {
        match kind {
            callback::LOBBY_CREATED => Some(Event::LobbyCreated(None)),
            callback::LOBBY_LIST => Some(Event::Lobbies(Vec::new())),
            callback::ITEMS_FOUND => Some(Event::Items(None)),
            _ => None,
        }
    }

    fn take(&mut self, event: Callback, awaited: bool, out: &mut Vec<Event>) {
        match event {
            Callback::Connected(connected) => self.connected = connected,
            // These come twice: to everybody and as the result of the call. The result counts.
            Callback::Event(Event::LobbyCreated(_)) if !awaited => {}
            Callback::Event(Event::LobbyEntered { .. }) if !awaited => {}
            Callback::LobbyList(_) | Callback::ItemsFound { .. } if !awaited => {}
            Callback::ItemsFound {
                search,
                count,
                total,
            } => {
                let workshop = self.workshop.as_ref().ok();
                out.push(Event::Items(
                    workshop.map(|w| w.found(search, count, total)),
                ));
            }
            Callback::Event(event) => out.push(event),
            Callback::LobbyList(count) => {
                let lobbies = { self.lobbies.as_ref() }.map(|l| l.listed(count));
                out.push(Event::Lobbies(lobbies.unwrap_or_default()));
            }
            Callback::FriendMessage { friend, message } => {
                let friends = self.friends.as_ref().ok();
                if let Some(line) = friends.and_then(|f| f.invitation(friend, message)) {
                    out.push(Event::Invited { friend, line });
                }
            }
            Callback::Call { call, kind, size } => {
                if self.calls.remove(&call).is_none() {
                    return;
                }
                match self.call_result(call, kind, size) {
                    Some(result) => self.take(result, true, out),
                    None => out.extend(Self::call_failed(kind)),
                }
            }
        }
    }

    fn awaits(&mut self, call: u64, kind: i32) -> SteamResult<()> {
        if call == 0 {
            return Err(SteamError::Refused("the call".to_owned()));
        }
        self.calls.insert(call, kind);
        Ok(())
    }
}

impl Backend for Library {
    fn me(&self) -> Option<Me> {
        if !self.connected || !matches!(self.role, Role::Player) {
            return None;
        }
        let id = self.user.as_ref().ok()?.id();
        let name = self.friends.as_ref().map(Friends::own_name);
        Some(Me {
            id,
            name: name.unwrap_or_default(),
        })
    }

    fn events(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        for event in self.callbacks() {
            self.take(event, false, &mut out);
        }
        if let Ok(servers) = &mut self.servers {
            servers.step(&mut out);
        }
        out
    }

    fn ticket(&mut self, server: TicketFor) -> SteamResult<Ticket> {
        part(&mut self.user)?.ticket(server)
    }

    fn cancel_ticket(&mut self, handle: u32) {
        if let Ok(user) = &self.user {
            user.cancel_ticket(handle);
        }
    }

    fn begin_check(&mut self, player: SteamId, ticket: &[u8]) -> SteamResult<()> {
        part(&mut self.user)?.begin_check(player, ticket)
    }

    fn end_check(&mut self, player: SteamId) {
        if let Ok(user) = &self.user {
            user.end_check(player);
        }
    }

    fn licence(&mut self, player: SteamId, app: u32) -> Licence {
        { self.user.as_ref() }.map_or(Licence::Unknown, |user| user.licence(player, app))
    }

    fn listen(&mut self) -> SteamResult<()> {
        part(&mut self.sockets)?.listen()
    }

    fn stop_listening(&mut self) {
        if let Ok(sockets) = &mut self.sockets {
            sockets.stop_listening();
        }
    }

    fn connect(&mut self, player: SteamId) -> SteamResult<LinkId> {
        part(&mut self.sockets)?.connect(player)
    }

    fn accept(&mut self, link: LinkId) -> bool {
        { self.sockets.as_ref() }.is_ok_and(|s| s.accept(link))
    }

    fn close(&mut self, link: LinkId) {
        if let Ok(sockets) = &self.sockets {
            sockets.close(link);
        }
    }

    fn send(&mut self, link: LinkId, bytes: &[u8], reliable: bool) -> bool {
        { self.sockets.as_ref() }.is_ok_and(|s| s.send(link, bytes, reliable))
    }

    fn receive(&mut self) -> Vec<(LinkId, Vec<u8>)> {
        { self.sockets.as_ref() }.map_or_else(|_| Vec::new(), Sockets::receive)
    }

    fn find_items(&mut self, words: &str, page: u32) -> SteamResult<()> {
        let call = part(&mut self.workshop)?.find(words, page);
        self.awaits(call, callback::ITEMS_FOUND)
    }

    fn item_states(&mut self, items: &[u64]) -> Vec<ItemState> {
        let workshop = self.workshop.as_ref();
        workshop.map_or_else(
            |_| Vec::new(),
            |w| items.iter().map(|i| w.state(*i)).collect(),
        )
    }

    fn subscribe(&mut self, item: u64, on: bool) -> SteamResult<()> {
        let call = part(&mut self.workshop)?.subscribe(item, on);
        let kind = if on {
            callback::SUBSCRIBED
        } else {
            callback::UNSUBSCRIBED
        };
        self.awaits(call, kind)
    }

    fn download_item(&mut self, item: u64) -> bool {
        self.workshop.as_ref().is_ok_and(|w| w.download(item))
    }

    fn owns(&mut self, app: u32) -> Option<bool> {
        self.apps.as_ref().ok().map(|a| a.owns(app))
    }

    fn achieve(&mut self, name: &str) -> SteamResult<bool> {
        part(&mut self.stats)?.achieve(name)
    }

    fn add_to_number(&mut self, name: &str, amount: f32) -> SteamResult<()> {
        part(&mut self.stats)?.add(name, amount)
    }

    fn store_numbers(&mut self) -> bool {
        self.stats.as_ref().is_ok_and(Stats::store)
    }

    fn achievements(&mut self) -> Option<Achievements> {
        self.stats.as_ref().ok().map(Stats::achievements)
    }

    fn number_kind(&mut self, name: &str) -> Option<NumberKind> {
        self.stats.as_ref().ok()?.kind(name)
    }

    fn create_lobby(&mut self, members: i32) -> SteamResult<()> {
        let call = part(&mut self.lobbies)?.create(members);
        self.awaits(call, callback::LOBBY_CREATED)
    }

    fn show_lobby(&mut self, lobby: LobbyId, public: bool) {
        if let Ok(lobbies) = &self.lobbies {
            lobbies.show(lobby, public);
        }
    }

    fn set_lobby_value(&mut self, lobby: LobbyId, key: &str, value: &str) {
        if let Ok(lobbies) = &self.lobbies {
            lobbies.set_value(lobby, key, value);
        }
    }

    fn lobby_value(&mut self, lobby: LobbyId, key: &str) -> String {
        { self.lobbies.as_ref() }.map_or_else(|_| String::new(), |l| l.value(lobby, key))
    }

    fn lobby_owner(&mut self, lobby: LobbyId) -> Option<SteamId> {
        self.lobbies.as_ref().ok()?.owner(lobby)
    }

    fn join_lobby(&mut self, lobby: LobbyId) -> SteamResult<()> {
        let call = part(&mut self.lobbies)?.join(lobby);
        self.awaits(call, callback::LOBBY_ENTERED)
    }

    fn leave_lobby(&mut self, lobby: LobbyId) {
        if let Ok(lobbies) = &self.lobbies {
            lobbies.leave(lobby);
        }
    }

    fn find_lobbies(&mut self, seen: &[String]) -> SteamResult<()> {
        let call = part(&mut self.lobbies)?.find(seen);
        self.awaits(call, callback::LOBBY_LIST)
    }

    fn find_servers(&mut self) -> SteamResult<()> {
        part(&mut self.servers)?.find()
    }

    fn stop_finding_servers(&mut self) {
        if let Ok(servers) = &mut self.servers {
            servers.stop();
        }
    }

    fn server_values(&mut self, server: SocketAddrV4) -> SteamResult<()> {
        part(&mut self.servers)?.ask(server)
    }

    fn ping_location(&mut self) -> Option<String> {
        self.sockets.as_ref().ok()?.ping_location()
    }

    fn ping_to(&mut self, location: &str) -> Option<u32> {
        self.sockets.as_ref().ok()?.ping_to(location)
    }

    fn friends(&mut self) -> Vec<Friend> {
        { self.friends.as_ref() }.map_or_else(|_| Vec::new(), Friends::all)
    }

    fn hear_invitations(&mut self) {
        if let Ok(friends) = &self.friends {
            friends.hear_invitations();
        }
    }

    fn set_presence(&mut self, values: &[(String, String)]) {
        if let Ok(friends) = &self.friends {
            friends.set_presence(values);
        }
    }

    fn invite(&mut self, friend: SteamId, line: &str) -> bool {
        { self.friends.as_ref() }.is_ok_and(|f| f.invite(friend, line))
    }

    fn publish(&mut self, fields: &ServerFields, values: &[(String, String)]) -> SteamResult<()> {
        let public = matches!(self.role, Role::Server(_, true));
        part(&mut self.game_server)?.publish(public, fields, values);
        Ok(())
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // What is still open is closed before the library goes.
        if let Ok(servers) = &mut self.servers {
            servers.close();
        }
        if let Ok(sockets) = &mut self.sockets {
            sockets.stop_listening();
        }
        if let Ok(server) = &mut self.game_server {
            server.close();
        }
        // SAFETY: the library has been started in this role and is not used after this. Its code
        // stays loaded.
        unsafe {
            match self.role {
                Role::Player => (self.core.shut_down)(),
                Role::Server(server, _) => (server.shut_down)(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_no_library_is_an_error() {
        let dir = std::env::temp_dir().join(format!("abyssal-steam-flat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("libsteam_api.so");
        std::fs::write(&path, b"this is definitely not a shared object").unwrap();
        let library = SteamLibrary {
            path,
            looks_like_emulator: false,
        };
        let opened = Library::player(&library);
        assert!(matches!(opened, Err(SteamError::Unavailable(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `ABYSSAL_STEAM_LIBRARY` names a library file. It is loaded, not started: no account is
    /// touched and no Steam is needed.
    #[test]
    #[ignore = "needs a Steam library"]
    fn a_library_has_all_functions() {
        let path = std::env::var_os("ABYSSAL_STEAM_LIBRARY").expect("the path of a library");
        let library = SteamLibrary {
            path: path.into(),
            looks_like_emulator: false,
        };
        assert_eq!(missing_functions(&library).unwrap(), Vec::<String>::new());
    }
}
