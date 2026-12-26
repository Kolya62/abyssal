// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the rest of Abyssal holds of Steam: a handle whose requests go to the one thread that
//! touches the library, and the answers that come back.
//!
//! Rules: `docs/specs/net-steam.md` §11. Nothing here waits: an answer is asked for with
//! [`Answer::poll`] until it is there. When Steam is not there or goes away, every answer is an
//! error and every connection ends.

use std::collections::HashMap;
use std::net::SocketAddrV4;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::backend::Backend;
use crate::types::{
    Achievements, CloseReason, Friend, ItemPage, ItemState, ListedServer, LobbyId, Me, NumberKind,
    Proof, Refusal, ServerFields, SteamId, Ticket, TicketFor,
};
use crate::worker::{Request, Worker};
use crate::{SteamError, SteamResult};

/// How Steam is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// The library is being started.
    Starting,
    /// It runs; the player, while they are logged on.
    Running(Option<Me>),
    /// There is no Steam, and why.
    Off(String),
}

/// What has happened that nobody has asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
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

/// What happens at one end of relay connections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayEvent {
    /// Somebody has connected.
    Opened(SteamId),
    /// A message has come.
    Message(SteamId, Vec<u8>),
    /// The connection has ended.
    Closed(SteamId, CloseReason),
}

/// A lobby or server that has been found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A player's server.
    Lobby {
        /// Its lobby.
        lobby: LobbyId,
        /// Its values by key.
        values: HashMap<String, String>,
        /// The time to it and back in milliseconds, if it can be estimated.
        ping: Option<u32>,
    },
    /// A server with an address.
    Server {
        /// As it is listed.
        server: ListedServer,
        /// Its values by key.
        values: HashMap<String, String>,
    },
    /// There are no more servers of players.
    LobbiesDone,
    /// There are no more servers with an address.
    ServersDone,
}

pub(crate) type Shared = Arc<Mutex<State>>;

/// Not on a hot path: the state is written when the player logs on or off, and read by menus and
/// when somebody joins.
pub(crate) fn state_of(shared: &Mutex<State>) -> MutexGuard<'_, State> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An answer that may still be on its way.
#[derive(Debug)]
pub struct Answer<T>(Receiver<T>);

impl<T> Answer<T> {
    /// The answer, once. An error if none can come any more.
    pub fn poll(&self) -> Option<SteamResult<T>> {
        match self.0.try_recv() {
            Ok(answer) => Some(Ok(answer)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(gone())),
        }
    }
}

pub(crate) fn gone() -> SteamError {
    SteamError::Unavailable("Steam is not running".to_owned())
}

/// Steam. Copies are handles of the same one; it ends with the last of them and of the connections.
#[derive(Debug, Clone)]
pub struct Steam {
    requests: Sender<Request>,
    state: Shared,
    /// How many relays there have been.
    relays: Arc<AtomicU64>,
}

impl Steam {
    /// Starts a library on a thread of its own. `open` runs there.
    #[must_use]
    pub fn start(open: impl FnOnce() -> SteamResult<Box<dyn Backend>> + Send + 'static) -> Self {
        let (steam, requests) = Self::handle();
        let state = Arc::clone(&steam.state);
        let told = Arc::clone(&state);
        let thread =
            std::thread::Builder::new()
                .name("steam".to_owned())
                .spawn(move || match open() {
                    Ok(backend) => Worker::new(backend, requests, state).run(),
                    Err(e) => *state_of(&state) = State::Off(e.to_string()),
                });
        if let Err(e) = thread {
            *state_of(&told) = State::Off(e.to_string());
        }
        steam
    }

    /// Steam without a thread: the caller turns the worker. For tests.
    #[must_use]
    pub fn by_hand(backend: Box<dyn Backend>) -> (Self, Worker) {
        let (steam, requests) = Self::handle();
        let state = Arc::clone(&steam.state);
        (steam, Worker::new(backend, requests, state))
    }

    fn handle() -> (Self, Receiver<Request>) {
        let (requests, received) = channel();
        let state = Arc::new(Mutex::new(State::Starting));
        let steam = Self {
            requests,
            state,
            relays: Arc::default(),
        };
        (steam, received)
    }

    /// How it is.
    #[must_use]
    pub fn state(&self) -> State {
        state_of(&self.state).clone()
    }

    /// The player, while they are logged on.
    #[must_use]
    pub fn me(&self) -> Option<Me> {
        match self.state() {
            State::Running(me) => me,
            State::Starting | State::Off(_) => None,
        }
    }

    /// Ends Steam for everybody who holds a handle, a ticket or a search, and waits until the library
    /// has been shut down, but not longer than `most`. A program must not exit before: the library
    /// falls over its own threads then. False if it takes longer.
    pub fn end(self, most: Duration) -> bool {
        let state = Arc::clone(&self.state);
        self.ask(Request::End);
        drop(self);
        let end = Instant::now() + most;
        loop {
            if matches!(&*state_of(&state), State::Off(_)) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A request the thread cannot take is dropped, and with it the way of its answer.
    fn ask(&self, request: Request) {
        if self.requests.send(request).is_err() {
            tracing::debug!("Steam is gone");
        }
    }

    fn question<T>(&self, request: impl FnOnce(Sender<T>) -> Request) -> Answer<T> {
        let (to, from) = channel();
        self.ask(request(to));
        Answer(from)
    }

    /// Makes a ticket for a server. It is good as long as the [`OwnTicket`] lives.
    #[must_use]
    pub fn ticket(&self, server: TicketFor) -> TicketRequest {
        TicketRequest {
            answer: self.question(|to| Request::Ticket(server, to)),
            requests: self.requests.clone(),
        }
    }

    /// Has the ticket of a player checked, and that they own `apps`. If they are let in,
    /// [`Steam::end_check`] has to follow when they are gone.
    #[must_use]
    pub fn check(
        &self,
        player: SteamId,
        ticket: Vec<u8>,
        apps: Vec<u32>,
    ) -> Answer<Result<Proof, Refusal>> {
        self.question(|answer| Request::Check {
            player,
            ticket,
            apps,
            answer,
        })
    }

    /// A player whose ticket has been checked, or is being checked, is gone.
    pub fn end_check(&self, player: SteamId) {
        self.ask(Request::EndCheck(player));
    }

    /// Lets other players connect to this one.
    #[must_use]
    pub fn listen(&self) -> Relay {
        self.relay(None)
    }

    /// Connects to a player who hosts.
    #[must_use]
    pub fn connect(&self, player: SteamId) -> Relay {
        self.relay(Some(player))
    }

    fn relay(&self, to: Option<SteamId>) -> Relay {
        let (events, received) = channel();
        let id = self.relays.fetch_add(1, Ordering::Relaxed);
        self.ask(Request::Relay { id, to, events });
        Relay {
            id,
            requests: self.requests.clone(),
            events: received,
        }
    }

    /// What happens from now on that nobody asks for.
    #[must_use]
    pub fn news(&self) -> Receiver<News> {
        let (to, from) = channel();
        self.ask(Request::News(to));
        from
    }

    /// Opens a lobby for this player's server and keeps its values up to date.
    #[must_use]
    pub fn open_lobby(&self, members: i32) -> OwnLobby {
        self.ask(Request::OpenLobby(members));
        OwnLobby {
            requests: self.requests.clone(),
            told: None,
        }
    }

    /// Enters a lobby; the answer is the values asked for and the player at its head.
    #[must_use]
    pub fn enter_lobby(&self, lobby: LobbyId) -> Answer<Option<(SteamId, String)>> {
        self.question(|to| Request::EnterLobby(lobby, to))
    }

    /// Looks for servers until the receiver is dropped or both kinds are done.
    #[must_use]
    pub fn find(&self) -> Receiver<Found> {
        let (to, from) = channel();
        self.ask(Request::Find(to));
        from
    }

    /// The player's friends.
    #[must_use]
    pub fn friends(&self) -> Answer<Vec<Friend>> {
        self.question(Request::Friends)
    }

    /// What friends see of the player: `None` for nothing.
    pub fn set_presence(&self, values: Vec<(String, String)>) {
        self.ask(Request::Presence(values));
    }

    /// Invites a friend with a line that joins the player's server.
    pub fn invite(&self, friend: SteamId, line: String) {
        self.ask(Request::Invite(friend, line));
    }

    /// Asks for a page of the Workshop's items: those that suit a text, or the popular ones. Pages count from 1.
    /// `None`: Steam does not answer.
    #[must_use]
    pub fn find_items(&self, words: String, page: u32) -> Answer<Option<ItemPage>> {
        self.question(|to| Request::FindItems(words, page, to))
    }

    /// What Steam has of these items on this machine.
    #[must_use]
    pub fn item_states(&self, items: Vec<u64>) -> Answer<Vec<ItemState>> {
        self.question(|to| Request::ItemStates(items, to))
    }

    /// Subscribes the player to an item, or ends that. Steam downloads it, or deletes it.
    pub fn subscribe(&self, item: u64, on: bool) {
        self.ask(Request::Subscribe(item, on));
    }

    /// Has an item downloaded, or a newer version of it.
    pub fn download_item(&self, item: u64) {
        self.ask(Request::DownloadItem(item));
    }

    /// Whether the player has these apps, as far as the library can say. Changes nothing.
    #[must_use]
    pub fn owns(&self, apps: Vec<u32>) -> Answer<Vec<Option<bool>>> {
        self.question(|to| Request::Owns(apps, to))
    }

    /// Gives the player an achievement, unless they have it.
    pub fn achieve(&self, name: String) {
        self.ask(Request::Achieve(name));
    }

    /// Adds to a number Steam keeps of the player. It is sent with [`Steam::store_numbers`], with
    /// the next achievement, or when Steam ends.
    pub fn add_to_number(&self, name: String, amount: f32) {
        self.ask(Request::AddToNumber(name, amount));
    }

    /// Sends the numbers that have changed.
    pub fn store_numbers(&self) {
        self.ask(Request::StoreNumbers);
    }

    /// The achievements there are, if Steam tells. Changes nothing.
    #[must_use]
    pub fn achievements(&self) -> Answer<Option<Achievements>> {
        self.question(Request::Achievements)
    }

    /// How Steam keeps these numbers. Changes nothing.
    #[must_use]
    pub fn number_kinds(&self, names: Vec<String>) -> Answer<Vec<Option<NumberKind>>> {
        self.question(|to| Request::NumberKinds(names, to))
    }

    /// Tells the list of servers about this dedicated one.
    pub fn publish(&self, fields: ServerFields, values: Vec<(String, String)>) {
        self.ask(Request::Publish(fields, values));
    }
}

/// A ticket that is being made.
#[derive(Debug)]
pub struct TicketRequest {
    answer: Answer<SteamResult<Ticket>>,
    requests: Sender<Request>,
}

impl TicketRequest {
    /// The ticket, once.
    pub fn poll(&self) -> Option<SteamResult<OwnTicket>> {
        let ticket = self.answer.poll()?.and_then(|made| made);
        Some(ticket.map(|ticket| OwnTicket {
            ticket,
            requests: self.requests.clone(),
        }))
    }
}

/// A ticket of this player. It is taken back when this is dropped.
#[derive(Debug)]
pub struct OwnTicket {
    ticket: Ticket,
    requests: Sender<Request>,
}

impl OwnTicket {
    /// What the server gets.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.ticket.bytes
    }
}

impl Drop for OwnTicket {
    fn drop(&mut self) {
        let _ = self
            .requests
            .send(Request::CancelTicket(self.ticket.handle));
    }
}

/// One end of relay connections: the listening one of a host, or that of a client. They close when
/// it is dropped, after what was sent reliably.
#[derive(Debug)]
pub struct Relay {
    id: u64,
    requests: Sender<Request>,
    events: Receiver<RelayEvent>,
}

impl Relay {
    /// Sends a message. What the library does not take unreliably it gets reliably.
    pub fn send(&self, to: SteamId, bytes: Vec<u8>, reliable: bool) {
        let _ = self.requests.send(Request::Send {
            relay: self.id,
            to,
            bytes,
            reliable,
        });
    }

    /// Ends the connection with somebody. No [`RelayEvent::Closed`] follows.
    pub fn close(&self, player: SteamId) {
        let _ = self.requests.send(Request::Close {
            relay: self.id,
            player,
        });
    }

    /// The next event. An error once Steam is gone.
    pub fn poll(&self) -> SteamResult<Option<RelayEvent>> {
        match self.events.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(gone()),
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::EndRelay(self.id));
    }
}

/// The lobby of this player's server. It is left when this is dropped.
#[derive(Debug)]
pub struct OwnLobby {
    requests: Sender<Request>,
    told: Option<(bool, Vec<(String, String)>)>,
}

impl OwnLobby {
    /// Who may see it, and what it says. The same again costs nothing.
    pub fn tell(&mut self, public: bool, values: Vec<(String, String)>) {
        let now = Some((public, values));
        if self.told == now {
            return;
        }
        if let Some((public, values)) = now.clone() {
            let _ = self.requests.send(Request::TellLobby(public, values));
        }
        self.told = now;
    }
}

impl Drop for OwnLobby {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::LeaveLobby);
    }
}

/// The address a listed server is asked for its values at.
pub(crate) fn query_address(server: &ListedServer) -> SocketAddrV4 {
    SocketAddrV4::new(*server.address.ip(), server.query_port)
}
