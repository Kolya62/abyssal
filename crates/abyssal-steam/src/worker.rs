// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The one thread that touches the library.
//!
//! Rules: `docs/specs/net-steam.md` §9.2, §11. It takes requests, passes on what the library says,
//! and owns what lasts: connections, the player's lobby, the search for servers.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddrV4;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use crate::SteamResult;
use crate::backend::{Backend, Event};
use crate::steam::{Found, News, RelayEvent, Shared, State, query_address, state_of};
use crate::types::{
    Achievements, CloseReason, Friend, ItemPage, ItemState, Licence, LinkChange, LinkId,
    ListedServer, LobbyId, NumberKind, Proof, Refusal, ServerFields, SteamId, Ticket, TicketFor,
};

/// How often the library is asked what has happened.
const EVENTS_EVERY: Duration = Duration::from_millis(10);
/// How long the thread sleeps while there are connections: messages must not wait.
const NAP: Duration = Duration::from_millis(1);
/// The most requests for lobbies in one search.
const MOST_SEARCHES: u32 = 25;
/// How long the internet list may take.
const SEARCH_TIME: Duration = Duration::from_secs(30);
/// The most servers that are asked for their values at once.
const MOST_ASKED: usize = 20;
/// How long the library gets to send what is still on its way before it is shut down.
const LAST_WORDS: Duration = Duration::from_millis(100);
/// The value that says where a lobby's server is on the relay network.
const PLACE: &str = "steampinglocation";
/// The values of a lobby that are read: those of `net-steam.md` §9.
pub const LOBBY_KEYS: [&str; 29] = [
    "servername",
    "name",
    "maxplayers",
    "maxplayernum",
    "haspassword",
    "message",
    "version",
    "playercount",
    "contentpackage",
    "contentpackagehash",
    "contentpackageid",
    "packagecount",
    "dlcpackages",
    "modeselectionmode",
    "subselectionmode",
    "voicechatenabled",
    "allowspectating",
    "allowrespawn",
    "traitors",
    "friendlyfireenabled",
    "karmaenabled",
    "gamestarted",
    "gamemode",
    "playstyle",
    "language",
    "submarine",
    PLACE,
    "pinglocation",
    "lobbyowner",
];

/// Who is told the head of a lobby and its server's name, or that the lobby cannot be entered.
type EntryAnswer = Sender<Option<(SteamId, String)>>;

/// Who is told the items of a search, or that Steam does not answer.
type ItemsAnswer = Sender<Option<ItemPage>>;

/// What the thread is asked for.
#[derive(Debug)]
pub(crate) enum Request {
    /// Steam ends now, whoever still holds something of it.
    End,
    Ticket(TicketFor, Sender<SteamResult<Ticket>>),
    CancelTicket(u32),
    Check {
        player: SteamId,
        ticket: Vec<u8>,
        apps: Vec<u32>,
        answer: Sender<Result<Proof, Refusal>>,
    },
    EndCheck(SteamId),
    /// Connections: to one player, or whoever comes.
    Relay {
        id: u64,
        to: Option<SteamId>,
        events: Sender<RelayEvent>,
    },
    Send {
        relay: u64,
        to: SteamId,
        bytes: Vec<u8>,
        reliable: bool,
    },
    Close {
        relay: u64,
        player: SteamId,
    },
    EndRelay(u64),
    News(Sender<News>),
    OpenLobby(i32),
    TellLobby(bool, Vec<(String, String)>),
    LeaveLobby,
    EnterLobby(LobbyId, EntryAnswer),
    Find(Sender<Found>),
    Friends(Sender<Vec<Friend>>),
    Presence(Vec<(String, String)>),
    Invite(SteamId, String),
    Publish(ServerFields, Vec<(String, String)>),
    /// Items of the Workshop that suit a text, or the popular ones; which page of them.
    FindItems(String, u32, ItemsAnswer),
    ItemStates(Vec<u64>, Sender<Vec<ItemState>>),
    Subscribe(u64, bool),
    DownloadItem(u64),
    Owns(Vec<u32>, Sender<Vec<Option<bool>>>),
    Achieve(String),
    AddToNumber(String, f32),
    StoreNumbers,
    Achievements(Sender<Option<Achievements>>),
    NumberKinds(Vec<String>, Sender<Vec<Option<NumberKind>>>),
}

/// One end of relay connections.
#[derive(Debug)]
struct End {
    id: u64,
    listens: bool,
    links: HashMap<SteamId, LinkId>,
    events: Sender<RelayEvent>,
}

/// A ticket that is being checked.
#[derive(Debug)]
struct Check {
    apps: Vec<u32>,
    answer: Sender<Result<Proof, Refusal>>,
}

/// The lobby of this player's server.
#[derive(Debug, Default)]
struct Lobby {
    /// Once it is there.
    id: Option<LobbyId>,
    /// What it is to say.
    says: Option<(bool, Vec<(String, String)>)>,
    /// What it says.
    said: HashMap<String, String>,
    shown: Option<bool>,
}

/// A search for servers.
#[derive(Debug)]
struct Search {
    found: Sender<Found>,
    /// Owners of lobbies that have been found.
    owners: HashSet<String>,
    requests: u32,
    lobbies_done: bool,
    /// Servers whose values have not been asked for yet.
    unasked: Vec<ListedServer>,
    asked: HashMap<SocketAddrV4, ListedServer>,
    since: Instant,
    /// The internet list says nothing new.
    list_done: bool,
    servers_done: bool,
}

/// Says that Steam is gone when the worker is, the library included.
#[derive(Debug)]
struct Ending(Shared);

impl Drop for Ending {
    fn drop(&mut self) {
        *state_of(&self.0) = State::Off("Steam has ended".to_owned());
    }
}

/// Turns requests into calls of the library, and what it says into answers.
#[derive(Debug)]
pub struct Worker {
    backend: Box<dyn Backend>,
    requests: Receiver<Request>,
    state: Shared,
    ends: Vec<End>,
    /// Tickets somebody holds.
    tickets: HashSet<u32>,
    checks: HashMap<SteamId, Check>,
    news: Vec<Sender<News>>,
    lobby: Option<Lobby>,
    /// Lobbies that were asked for and are not wanted any more.
    unwanted_lobbies: u32,
    /// Who waits for the items of the search that runs, and the search after it.
    items_asked: Option<ItemsAnswer>,
    items_wanted: Option<(String, u32, ItemsAnswer)>,
    entering: Option<(LobbyId, EntryAnswer)>,
    /// The lobby of the server the player is on.
    inside: Option<LobbyId>,
    search: Option<Search>,
    /// Achievements Steam has taken or had in this run.
    achieved: HashSet<String>,
    /// Numbers have changed that Steam has not been sent.
    unsent: bool,
    /// The last field, so that the library is shut down before anybody hears that it is.
    _ending: Ending,
}

impl Worker {
    pub(crate) fn new(
        backend: Box<dyn Backend>,
        requests: Receiver<Request>,
        state: Shared,
    ) -> Self {
        *state_of(&state) = State::Running(backend.me());
        Self {
            backend,
            requests,
            _ending: Ending(Shared::clone(&state)),
            state,
            ends: Vec::new(),
            tickets: HashSet::new(),
            checks: HashMap::new(),
            news: Vec::new(),
            lobby: None,
            unwanted_lobbies: 0,
            items_asked: None,
            items_wanted: None,
            entering: None,
            inside: None,
            search: None,
            achieved: HashSet::new(),
            unsent: false,
        }
    }

    /// Works until nobody holds a handle any more or somebody ends it.
    pub(crate) fn run(mut self) {
        let mut events_at = Instant::now();
        loop {
            let nap = if self.ends.is_empty() {
                EVENTS_EVERY
            } else {
                NAP
            };
            match self.requests.recv_timeout(nap) {
                Ok(Request::End) => break,
                Ok(request) => self.take(request),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if !self.take_requests() {
                break;
            }
            if Instant::now() >= events_at {
                events_at = Instant::now() + EVENTS_EVERY;
                self.read_events();
            }
            self.read_messages();
        }
        self.end();
        std::thread::sleep(LAST_WORDS);
    }

    /// Does everything there is to do once. False when nobody holds a handle any more or
    /// somebody has ended it.
    pub fn turn(&mut self) -> bool {
        let held = self.take_requests();
        self.read_events();
        self.read_messages();
        held
    }

    fn take_requests(&mut self) -> bool {
        loop {
            match self.requests.try_recv() {
                Ok(Request::End) | Err(TryRecvError::Disconnected) => return false,
                Ok(request) => self.take(request),
                Err(TryRecvError::Empty) => return true,
            }
        }
    }

    fn take(&mut self, request: Request) {
        match request {
            // Both places that read requests look for it themselves.
            Request::End => {}
            Request::Ticket(server, answer) => {
                let made = self.backend.ticket(server);
                let handle = made.as_ref().ok().map(|t| t.handle);
                let wanted = answer.send(made).is_ok();
                if let Some(handle) = handle {
                    self.tickets.insert(handle);
                    if !wanted {
                        self.cancel_ticket(handle);
                    }
                }
            }
            Request::CancelTicket(handle) => self.cancel_ticket(handle),
            Request::Check {
                player,
                ticket,
                apps,
                answer,
            } => match self.backend.begin_check(player, &ticket) {
                Ok(()) => {
                    self.checks.insert(player, Check { apps, answer });
                }
                Err(e) => {
                    tracing::info!("Steam does not check a player's ticket: {e}");
                    let _ = answer.send(Err(Refusal::Ticket));
                }
            },
            Request::EndCheck(player) => {
                self.checks.remove(&player);
                self.backend.end_check(player);
            }
            Request::Relay { id, to, events } => self.open_end(id, to, events),
            Request::Send {
                relay,
                to,
                bytes,
                reliable,
            } => {
                let end = self.ends.iter().find(|e| e.id == relay);
                let Some(&link) = end.and_then(|e| e.links.get(&to)) else {
                    return;
                };
                let sent = self.backend.send(link, &bytes, reliable)
                    || (!reliable && self.backend.send(link, &bytes, true));
                if !sent {
                    tracing::debug!("Steam has not sent a message of {} bytes", bytes.len());
                }
            }
            Request::Close { relay, player } => {
                let end = self.ends.iter_mut().find(|e| e.id == relay);
                if let Some(link) = end.and_then(|e| e.links.remove(&player)) {
                    self.backend.close(link);
                }
            }
            Request::EndRelay(id) => {
                if let Some(k) = self.ends.iter().position(|e| e.id == id) {
                    let end = self.ends.remove(k);
                    self.close_end(&end);
                }
            }
            Request::News(to) => {
                self.news.push(to);
                self.backend.hear_invitations();
            }
            Request::OpenLobby(members) => {
                self.leave_own_lobby();
                match self.backend.create_lobby(members) {
                    Ok(()) => self.lobby = Some(Lobby::default()),
                    Err(e) => tracing::warn!("no lobby for the server: {e}"),
                }
            }
            Request::TellLobby(public, values) => {
                if let Some(lobby) = &mut self.lobby {
                    lobby.says = Some((public, values));
                    self.write_lobby();
                }
            }
            Request::LeaveLobby => self.leave_own_lobby(),
            Request::EnterLobby(lobby, answer) => self.enter_lobby(lobby, answer),
            Request::Find(found) => self.find(found),
            Request::Friends(answer) => {
                let _ = answer.send(self.backend.friends());
            }
            Request::Presence(values) => {
                // Whoever says nothing about a server any more is on none.
                if values.is_empty()
                    && let Some(lobby) = self.inside.take()
                {
                    self.backend.leave_lobby(lobby);
                }
                self.backend.set_presence(&values);
            }
            Request::Invite(friend, line) => {
                if !self.backend.invite(friend, &line) {
                    tracing::warn!("Steam has not sent the invitation");
                }
            }
            Request::Publish(fields, values) => {
                if let Err(e) = self.backend.publish(&fields, &values) {
                    tracing::warn!("the server is not in Steam's list: {e}");
                }
            }
            Request::FindItems(words, page, answer) => {
                // One search at a time; of those that wait only the last one matters.
                self.items_wanted = Some((words, page, answer));
                self.find_items();
            }
            Request::ItemStates(items, answer) => {
                let _ = answer.send(self.backend.item_states(&items));
            }
            Request::Subscribe(item, on) => {
                if let Err(e) = self.backend.subscribe(item, on) {
                    tracing::warn!("Steam does not change the subscription: {e}");
                }
            }
            Request::Owns(apps, answer) => {
                let owned = apps.iter().map(|a| self.backend.owns(*a));
                let _ = answer.send(owned.collect());
            }
            Request::Achieve(name) => self.achieve(name),
            Request::AddToNumber(name, amount) => match self.backend.add_to_number(&name, amount) {
                Ok(()) => self.unsent = true,
                Err(e) => tracing::warn!("a number does not grow: {e}"),
            },
            Request::StoreNumbers => self.store_numbers(),
            Request::Achievements(answer) => {
                let _ = answer.send(self.backend.achievements());
            }
            Request::NumberKinds(names, answer) => {
                let kinds = names.iter().map(|n| self.backend.number_kind(n));
                let _ = answer.send(kinds.collect());
            }
            Request::DownloadItem(item) => {
                if !self.backend.download_item(item) {
                    tracing::warn!("Steam does not download the item {item}");
                }
            }
        }
    }

    // ---- achievements and numbers ----

    fn achieve(&mut self, name: String) {
        if self.achieved.contains(&name) {
            return;
        }
        match self.backend.achieve(&name) {
            Ok(new) => {
                if new {
                    tracing::info!("new achievement: {name}");
                    self.unsent = true;
                    self.store_numbers();
                }
                self.achieved.insert(name);
            }
            // Steam may not have this one, or may not be ready: it is tried again next time.
            Err(e) => tracing::warn!("no achievement: {e}"),
        }
    }

    fn store_numbers(&mut self) {
        if self.unsent {
            // What has not been sent is tried again with the next change, and at the end.
            self.unsent = !self.backend.store_numbers();
            if self.unsent {
                tracing::warn!("Steam does not take the achievements and numbers now");
            }
        }
    }

    // ---- the Workshop ----

    fn find_items(&mut self) {
        if self.items_asked.is_some() {
            return;
        }
        let Some((words, page, answer)) = self.items_wanted.take() else {
            return;
        };
        match self.backend.find_items(&words, page) {
            Ok(()) => self.items_asked = Some(answer),
            Err(e) => {
                tracing::warn!("no items of the Workshop: {e}");
                let _ = answer.send(None);
            }
        }
    }

    // ---- connections ----

    fn open_end(&mut self, id: u64, to: Option<SteamId>, events: Sender<RelayEvent>) {
        let mut end = End {
            id,
            listens: to.is_none(),
            links: HashMap::new(),
            events,
        };
        let opened = match to {
            None => self.backend.listen(),
            Some(player) => self.backend.connect(player).map(|link| {
                end.links.insert(player, link);
            }),
        };
        // Without the end its events end, which says that there is no connection.
        match opened {
            Ok(()) => self.ends.push(end),
            Err(e) => tracing::warn!("no connections over Steam: {e}"),
        }
    }

    fn close_end(&mut self, end: &End) {
        for link in end.links.values() {
            self.backend.close(*link);
        }
        if end.listens && !self.ends.iter().any(|e| e.listens) {
            self.backend.stop_listening();
        }
    }

    fn link_changed(&mut self, link: LinkId, player: SteamId, change: LinkChange) {
        match change {
            LinkChange::Wanted => {
                let Some(end) = self.ends.iter_mut().find(|e| e.listens) else {
                    self.backend.close(link);
                    return;
                };
                if end.links.get(&player) == Some(&link) {
                    return;
                }
                if !self.backend.accept(link) {
                    self.backend.close(link);
                    return;
                }
                if let Some(old) = end.links.insert(player, link) {
                    self.backend.close(old);
                    let _ = end
                        .events
                        .send(RelayEvent::Closed(player, CloseReason::Closed));
                }
                let _ = end.events.send(RelayEvent::Opened(player));
            }
            LinkChange::Open => {}
            LinkChange::Closed(reason) => {
                self.backend.close(link);
                let end = { self.ends.iter_mut() }.find(|e| e.links.get(&player) == Some(&link));
                if let Some(end) = end {
                    end.links.remove(&player);
                    let _ = end.events.send(RelayEvent::Closed(player, reason));
                }
            }
        }
    }

    fn read_messages(&mut self) {
        if self.ends.is_empty() {
            return;
        }
        for (link, bytes) in self.backend.receive() {
            for end in &self.ends {
                let from = end.links.iter().find(|(_, l)| **l == link);
                if let Some((player, _)) = from {
                    let _ = end.events.send(RelayEvent::Message(*player, bytes));
                    break;
                }
            }
        }
    }

    // ---- what the library says ----

    fn read_events(&mut self) {
        // What has been sent before a connection ended comes first.
        self.read_messages();
        for event in self.backend.events() {
            match event {
                Event::Checked {
                    player,
                    owner,
                    valid,
                } => self.checked(player, owner, valid),
                Event::Link {
                    link,
                    player,
                    change,
                } => {
                    if matches!(change, LinkChange::Closed(_)) {
                        self.read_messages();
                    }
                    self.link_changed(link, player, change);
                }
                Event::LobbyCreated(id) => self.lobby_created(id),
                Event::LobbyEntered { lobby, inside } => self.lobby_entered(lobby, inside),
                Event::Lobbies(lobbies) => self.lobbies_found(&lobbies),
                Event::Server(server) => {
                    if let Some(search) = &mut self.search
                        && server.responded
                    {
                        search.unasked.push(server);
                    }
                }
                Event::ServersDone => {
                    if let Some(search) = &mut self.search {
                        search.list_done = true;
                    }
                }
                Event::ServerValues { server, values } => self.server_answered(server, values),
                Event::Items(page) => {
                    if let Some(answer) = self.items_asked.take() {
                        let _ = answer.send(page);
                    }
                    self.find_items();
                }
                Event::JoinLine(line) => self.tell_news(&News::JoinLine(line)),
                Event::JoinLobby(lobby) => self.tell_news(&News::JoinLobby(lobby)),
                Event::Invited { friend, line } => self.tell_news(&News::Invited { friend, line }),
            }
        }
        self.step_search();
        let unplaced = { self.lobby.as_ref() }.is_some_and(|l| !l.said.contains_key(PLACE));
        if unplaced {
            self.write_lobby();
        }
        let me = self.backend.me();
        let mut state = state_of(&self.state);
        if !matches!(&*state, State::Running(known) if *known == me) {
            *state = State::Running(me);
        }
    }

    fn tell_news(&mut self, news: &News) {
        self.news.retain(|to| to.send(news.clone()).is_ok());
    }

    fn checked(&mut self, player: SteamId, owner: SteamId, valid: bool) {
        // Later answers about the same player change nothing.
        let Some(Check { apps, answer }) = self.checks.remove(&player) else {
            return;
        };
        let owns = |app: &u32| self.backend.licence(player, *app) != Licence::NotOwned;
        let refusal = if !valid {
            Some(Refusal::Ticket)
        } else if !{ apps }.iter().all(owns) {
            Some(Refusal::Licence)
        } else {
            None
        };
        let proof = Proof { id: player, owner };
        let told = answer.send(refusal.map_or(Ok(proof), Err));
        if refusal.is_some() || told.is_err() {
            self.backend.end_check(player);
        }
    }

    // ---- lobbies ----

    fn leave_own_lobby(&mut self) {
        if let Some(lobby) = self.lobby.take() {
            match lobby.id {
                Some(id) => self.backend.leave_lobby(id),
                None => self.unwanted_lobbies += 1,
            }
        }
    }

    fn lobby_created(&mut self, id: Option<LobbyId>) {
        if self.unwanted_lobbies > 0 {
            self.unwanted_lobbies -= 1;
            if let Some(id) = id {
                self.backend.leave_lobby(id);
            }
            return;
        }
        let Some(id) = id else {
            tracing::warn!("Steam has made no lobby for the server");
            self.lobby = None;
            return;
        };
        if let Some(lobby) = &mut self.lobby {
            lobby.id = Some(id);
            self.write_lobby();
        }
    }

    fn write_lobby(&mut self) {
        let Some(lobby) = &mut self.lobby else {
            return;
        };
        let (Some(id), Some((public, values))) = (lobby.id, &lobby.says) else {
            return;
        };
        let owner = self.backend.me().map(|me| account_text(me.id));
        let owner = owner.map(|text| ("lobbyowner".to_owned(), text));
        // Known only some time after Steam has started.
        let place = self.backend.ping_location();
        let place = place.map(|text| (PLACE.to_owned(), text));
        for (key, value) in values.iter().chain(&owner).chain(&place) {
            if lobby.said.get(key) != Some(value) {
                self.backend.set_lobby_value(id, key, value);
                lobby.said.insert(key.clone(), value.clone());
            }
        }
        // It is shown when it has something to show.
        if lobby.shown != Some(*public) {
            self.backend.show_lobby(id, *public);
            lobby.shown = Some(*public);
        }
    }

    fn enter_lobby(&mut self, lobby: LobbyId, answer: EntryAnswer) {
        if let Some(old) = self.inside.take() {
            self.backend.leave_lobby(old);
        }
        match self.backend.join_lobby(lobby) {
            Ok(()) => self.entering = Some((lobby, answer)),
            Err(e) => {
                tracing::warn!("the lobby cannot be entered: {e}");
                let _ = answer.send(None);
            }
        }
    }

    fn lobby_entered(&mut self, lobby: LobbyId, inside: bool) {
        let Some((_, answer)) = self.entering.take_if(|(wanted, _)| *wanted == lobby) else {
            return;
        };
        let owner = inside.then(|| self.backend.lobby_owner(lobby)).flatten();
        if inside {
            self.inside = Some(lobby);
        }
        let name = self.backend.lobby_value(lobby, "servername");
        let _ = answer.send(owner.map(|owner| (owner, name)));
    }

    // ---- the search ----

    fn find(&mut self, found: Sender<Found>) {
        self.stop_search();
        let mut search = Search {
            found,
            owners: HashSet::new(),
            requests: 1,
            lobbies_done: false,
            unasked: Vec::new(),
            asked: HashMap::new(),
            since: Instant::now(),
            list_done: false,
            servers_done: false,
        };
        if let Err(e) = self.backend.find_lobbies(&[]) {
            tracing::debug!("no lobbies: {e}");
            search.lobbies_done = true;
            let _ = search.found.send(Found::LobbiesDone);
        }
        if let Err(e) = self.backend.find_servers() {
            tracing::debug!("no internet servers: {e}");
            search.list_done = true;
        }
        self.search = Some(search);
    }

    fn stop_search(&mut self) {
        if self.search.take().is_some() {
            self.backend.stop_finding_servers();
        }
    }

    fn lobbies_found(&mut self, lobbies: &[LobbyId]) {
        let Some(search) = &mut self.search else {
            return;
        };
        let known = search.owners.len();
        // Nobody looks at the list any more.
        let mut left = false;
        for &lobby in lobbies {
            let read = |key: &str| (key.to_owned(), self.backend.lobby_value(lobby, key));
            let values: HashMap<_, _> = { LOBBY_KEYS.into_iter().map(read) }
                .filter(|(_, value)| !value.is_empty())
                .collect();
            let owner = values.get("lobbyowner").cloned().unwrap_or_default();
            if !search.owners.insert(owner) {
                continue;
            }
            let place = { values.get(PLACE) }.or_else(|| values.get("pinglocation"));
            let ping = place.and_then(|place| self.backend.ping_to(place));
            let news = Found::Lobby {
                lobby,
                values,
                ping,
            };
            left |= search.found.send(news).is_err();
        }
        if left {
            self.stop_search();
            return;
        }
        // Nothing new: asking again would bring the same.
        let more = search.owners.len() > known && search.requests < MOST_SEARCHES;
        search.requests += 1;
        let seen: Vec<String> = search.owners.iter().cloned().collect();
        if !more || self.backend.find_lobbies(&seen).is_err() {
            search.lobbies_done = true;
            let _ = search.found.send(Found::LobbiesDone);
        }
    }

    fn server_answered(&mut self, address: SocketAddrV4, values: Option<HashMap<String, String>>) {
        let Some(search) = &mut self.search else {
            return;
        };
        if let Some(server) = search.asked.remove(&address)
            && let Some(values) = values
        {
            let left = search.found.send(Found::Server { server, values });
            if left.is_err() {
                self.stop_search();
            }
        }
    }

    fn step_search(&mut self) {
        let Some(search) = &mut self.search else {
            return;
        };
        if !search.list_done && search.since.elapsed() > SEARCH_TIME {
            search.list_done = true;
            self.backend.stop_finding_servers();
        }
        while search.asked.len() < MOST_ASKED
            && let Some(server) = search.unasked.pop()
        {
            let address = query_address(&server);
            if self.backend.server_values(address).is_ok() {
                search.asked.insert(address, server);
            }
        }
        let idle = search.list_done && search.unasked.is_empty() && search.asked.is_empty();
        if idle && !search.servers_done {
            search.servers_done = true;
            let _ = search.found.send(Found::ServersDone);
        }
        if search.servers_done && search.lobbies_done {
            self.stop_search();
        }
    }

    fn cancel_ticket(&mut self, handle: u32) {
        if self.tickets.remove(&handle) {
            self.backend.cancel_ticket(handle);
        }
    }

    // ---- the end ----

    fn end(&mut self) {
        self.store_numbers();
        self.stop_search();
        self.leave_own_lobby();
        if let Some(lobby) = self.inside.take() {
            self.backend.leave_lobby(lobby);
        }
        for end in std::mem::take(&mut self.ends) {
            self.close_end(&end);
        }
        for (player, _) in std::mem::take(&mut self.checks) {
            self.backend.end_check(player);
        }
        for handle in std::mem::take(&mut self.tickets) {
            self.backend.cancel_ticket(handle);
        }
    }
}

/// Reads an account as people and files write it (`net-steam.md` §8).
#[must_use]
pub fn account_from_text(text: &str) -> Option<SteamId> {
    let start = |start: &str| {
        let (head, rest) = text.split_at_checked(start.len())?;
        head.eq_ignore_ascii_case(start).then_some(rest)
    };
    let digits = start("STEAM64_").unwrap_or(text);
    if let Ok(id) = digits.parse::<u64>() {
        // A smaller number is something else, a session's for example.
        return (id >> 32 & 0xF_FFFF != 0).then_some(SteamId(id));
    }
    let mut parts = start("STEAM_")?.split(':');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let (universe, odd, number) = (next()?, next()?, next()?);
    let fits = universe < 1 << 8 && odd < 2 && number < 1 << 31;
    let usual = 1 << 52 | 1 << 32;
    let id = SteamId(universe << 56 | usual | number << 1 | odd);
    (parts.next().is_none() && fits).then_some(id)
}

/// An account as the game writes it (`net-steam.md` §8).
#[must_use]
pub fn account_text(id: SteamId) -> String {
    let id = id.0;
    if id >> 32 & 0xF_FFFF == 1 && id >> 52 & 0xF == 1 {
        format!("STEAM_{}:{}:{}", id >> 56, id & 1, id >> 1 & 0x7FFF_FFFF)
    } else {
        format!("STEAM64_{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_written_and_read() {
        for (id, text) in [
            (76_561_197_960_265_999, "STEAM_1:1:135"),
            (76_561_197_960_265_728, "STEAM_1:0:0"),
            // A lobby is no usual account.
            (109_775_240_917_188_608, "STEAM64_109775240917188608"),
        ] {
            assert_eq!(account_text(SteamId(id)), text);
            assert_eq!(account_from_text(text), Some(SteamId(id)));
            assert_eq!(account_from_text(&id.to_string()), Some(SteamId(id)));
        }
        assert_eq!(
            account_from_text("steam_1:1:135"),
            account_from_text("STEAM_1:1:135")
        );
        for wrong in [
            "",
            "7",
            "STEAM_",
            "STEAM_1:1",
            "STEAM_1:2:3",
            "STEAM_1:1:3:4",
            "STEAM_300:1:1",
        ] {
            assert_eq!(account_from_text(wrong), None, "{wrong}");
        }
    }
}
