// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A little Steam in memory, for tests.
//!
//! Rules: `docs/specs/net-steam.md` §11. It connects the accounts of one test with each other and
//! with nothing else. Its tickets are numbers in its own memory: no library and no server outside
//! could take them for real ones.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::net::SocketAddrV4;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::backend::{Backend, Event};
use crate::types::{
    Achievements, CloseReason, Friend, ItemPage, ItemState, Licence, LinkChange, LinkId,
    ListedServer, LobbyId, Me, NumberKind, ServerFields, SteamId, Ticket, TicketFor, WorkshopItem,
};
use crate::{SteamError, SteamResult};

/// How the bytes of a ticket begin.
const TICKET: &[u8] = b"no real ticket ";

#[derive(Debug, Default)]
struct Account {
    name: String,
    /// It can neither send nor receive.
    cut_off: bool,
    listens: bool,
    events: VecDeque<Event>,
    arrived: VecDeque<(LinkId, Vec<u8>)>,
    /// What it owns.
    apps: HashSet<u32>,
    /// Who owns its copy, if it is somebody else.
    owner: Option<SteamId>,
    presence: Vec<(String, String)>,
    friends: Vec<SteamId>,
    /// The items it is subscribed to.
    items: HashSet<u64>,
    /// Its achievements and numbers: as this machine has them, and as Steam's servers do.
    records: [Records; 2],
    /// The servers cannot be reached.
    offline: bool,
}

/// What Steam keeps of a player.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Records {
    /// The achievements.
    pub achievements: BTreeSet<String>,
    /// The numbers.
    pub numbers: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, Copy)]
struct Link {
    from: SteamId,
    to: SteamId,
    open: bool,
}

#[derive(Debug, Clone, Copy)]
struct Made {
    account: SteamId,
    server: TicketFor,
}

#[derive(Debug, Default)]
struct FakeLobby {
    owner: Option<SteamId>,
    public: bool,
    values: HashMap<String, String>,
    members: HashSet<SteamId>,
}

#[derive(Debug, Default)]
struct Net {
    accounts: HashMap<SteamId, Account>,
    links: HashMap<LinkId, Link>,
    tickets: HashMap<u32, Made>,
    /// Who checks whom.
    checks: HashSet<(SteamId, SteamId)>,
    lobbies: Vec<(LobbyId, FakeLobby)>,
    servers: Vec<(ListedServer, HashMap<String, String>)>,
    /// The achievements of the game, and its numbers with how they are kept.
    achievements: Vec<String>,
    numbers: HashMap<String, NumberKind>,
    /// The Workshop, and where subscribers have its items.
    workshop: Vec<(WorkshopItem, Option<PathBuf>)>,
    /// How many unreliable messages are lost before the next one arrives.
    lose: u32,
    unreliable: u32,
    /// Tickets are not answered at all.
    silent: bool,
    next: u32,
}

impl Net {
    fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn tell(&mut self, player: SteamId, event: Event) {
        if let Some(account) = self.accounts.get_mut(&player).filter(|a| !a.cut_off) {
            account.events.push_back(event);
        }
    }

    fn other(&self, link: LinkId, player: SteamId) -> Option<SteamId> {
        let ends = self.links.get(&link)?;
        Some(if ends.from == player {
            ends.to
        } else {
            ends.from
        })
    }
}

/// The accounts of a test and what is between them.
#[derive(Debug, Clone, Default)]
pub struct FakeNetwork(Arc<Mutex<Net>>);

impl FakeNetwork {
    /// Nobody yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn net(&self) -> MutexGuard<'_, Net> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, player: SteamId, change: impl FnOnce(&mut Account)) {
        if let Some(account) = self.net().accounts.get_mut(&player) {
            change(account);
        }
    }

    /// Steam as an account sees it.
    #[must_use]
    pub fn account(&self, id: SteamId, name: &str) -> FakeSteam {
        let account = Account {
            name: name.to_owned(),
            ..Account::default()
        };
        self.net().accounts.insert(id, account);
        FakeSteam {
            net: self.clone(),
            id,
        }
    }

    /// Cuts an account off, without anybody being told; or connects it again.
    pub fn cut_off(&self, player: SteamId, off: bool) {
        self.change(player, |a| a.cut_off = off);
    }

    /// Loses so many unreliable messages of each row of them.
    pub fn lose(&self, of_each: u32) {
        self.net().lose = of_each;
    }

    /// Answers no question about tickets any more.
    pub fn fall_silent(&self) {
        self.net().silent = true;
    }

    /// Gives an account an app.
    pub fn give(&self, player: SteamId, app: u32) {
        self.change(player, |a| {
            a.apps.insert(app);
        });
    }

    /// Lets an account play with the copy of another.
    pub fn lend(&self, player: SteamId, owner: SteamId) {
        self.change(player, |a| a.owner = Some(owner));
    }

    /// Makes two accounts friends.
    pub fn befriend(&self, one: SteamId, other: SteamId) {
        self.change(one, |a| a.friends.push(other));
        self.change(other, |a| a.friends.push(one));
    }

    /// Steam ends the connections of an account with this reason.
    pub fn break_links(&self, player: SteamId, reason: CloseReason) {
        let mut net = self.net();
        let hers = |l: &Link| l.from == player || l.to == player;
        let links: Vec<_> = { net.links.iter() }
            .filter(|(_, l)| hers(l))
            .map(|(id, l)| (*id, *l))
            .collect();
        for (link, ends) in links {
            net.links.remove(&link);
            for (at, player) in [(ends.from, ends.to), (ends.to, ends.from)] {
                let change = LinkChange::Closed(reason);
                net.tell(
                    at,
                    Event::Link {
                        link,
                        player,
                        change,
                    },
                );
            }
        }
    }

    /// Puts a server into the internet list.
    pub fn list_server(&self, server: ListedServer, values: HashMap<String, String>) {
        self.net().servers.push((server, values));
    }

    /// Whether a server still checks a player.
    #[must_use]
    pub fn is_checked(&self, server: SteamId, player: SteamId) -> bool {
        self.net().checks.contains(&(server, player))
    }

    /// How many tickets are good.
    #[must_use]
    pub fn tickets(&self) -> usize {
        self.net().tickets.len()
    }

    /// The game has these achievements and numbers.
    pub fn set_records(&self, achievements: &[&str], numbers: &[(&str, NumberKind)]) {
        let mut net = self.net();
        net.achievements = achievements.iter().map(|&a| a.to_owned()).collect();
        net.numbers = { numbers.iter() }
            .map(|&(n, k)| (n.to_owned(), k))
            .collect();
    }

    /// Whether what a player achieves cannot be sent to Steam's servers.
    pub fn set_offline(&self, player: SteamId, offline: bool) {
        self.change(player, |a| a.offline = offline);
    }

    /// What Steam's servers have of a player.
    #[must_use]
    pub fn records(&self, player: SteamId) -> Records {
        let net = self.net();
        { net.accounts.get(&player) }.map_or_else(Records::default, |a| a.records[1].clone())
    }

    /// Puts an item into the Workshop. `folder`: where subscribers have it; `None`: it is being downloaded for ever.
    pub fn add_item(&self, item: WorkshopItem, folder: Option<PathBuf>) {
        self.net().workshop.push((item, folder));
    }

    /// What friends see of an account.
    #[must_use]
    pub fn presence(&self, player: SteamId) -> Vec<(String, String)> {
        let net = self.net();
        { net.accounts.get(&player) }.map_or_else(Vec::new, |a| a.presence.clone())
    }

    /// The values of the lobby of an account, and whether everybody sees it.
    #[must_use]
    pub fn lobby_of(&self, owner: SteamId) -> Option<(bool, HashMap<String, String>)> {
        let net = self.net();
        let lobby = net.lobbies.iter().find(|(_, l)| l.owner == Some(owner));
        lobby.map(|(_, l)| (l.public, l.values.clone()))
    }
}

/// Steam as one account sees it.
#[derive(Debug)]
pub struct FakeSteam {
    net: FakeNetwork,
    id: SteamId,
}

impl FakeSteam {
    fn lobby<T>(&self, id: LobbyId, look: impl FnOnce(&mut FakeLobby) -> T) -> Option<T> {
        let mut net = self.net.net();
        let lobby = net.lobbies.iter_mut().find(|(l, _)| *l == id);
        lobby.map(|(_, lobby)| look(lobby))
    }
}

impl Backend for FakeSteam {
    fn me(&self) -> Option<Me> {
        let net = self.net.net();
        let account = net.accounts.get(&self.id).filter(|a| !a.cut_off)?;
        Some(Me {
            id: self.id,
            name: account.name.clone(),
        })
    }

    fn events(&mut self) -> Vec<Event> {
        let mut net = self.net.net();
        let account = net.accounts.get_mut(&self.id).filter(|a| !a.cut_off);
        account.map_or_else(Vec::new, |a| a.events.drain(..).collect())
    }

    fn ticket(&mut self, server: TicketFor) -> SteamResult<Ticket> {
        let mut net = self.net.net();
        let handle = net.number();
        let account = self.id;
        net.tickets.insert(handle, Made { account, server });
        let bytes = [TICKET, &handle.to_le_bytes()].concat();
        Ok(Ticket { handle, bytes })
    }

    fn cancel_ticket(&mut self, handle: u32) {
        self.net.net().tickets.remove(&handle);
    }

    fn begin_check(&mut self, player: SteamId, ticket: &[u8]) -> SteamResult<()> {
        let mut net = self.net.net();
        let number = ticket.strip_prefix(TICKET).and_then(|n| n.try_into().ok());
        let Some(number) = number.map(u32::from_le_bytes) else {
            return Err(SteamError::Refused("the ticket, number 1".to_owned()));
        };
        if !net.checks.insert((self.id, player)) {
            return Err(SteamError::Refused("the ticket, number 2".to_owned()));
        }
        if net.silent {
            return Ok(());
        }
        let made = net.tickets.get(&number).copied();
        let for_me = |server| match server {
            TicketFor::Player(host) => host == self.id,
            TicketFor::Address(_) => true,
        };
        let valid = made.is_some_and(|m| m.account == player && for_me(m.server));
        let owner = { net.accounts.get(&player) }.and_then(|a| a.owner);
        let event = Event::Checked {
            player,
            owner: owner.unwrap_or(player),
            valid,
        };
        net.tell(self.id, event);
        Ok(())
    }

    fn end_check(&mut self, player: SteamId) {
        self.net.net().checks.remove(&(self.id, player));
    }

    fn licence(&mut self, player: SteamId, app: u32) -> Licence {
        let net = self.net.net();
        if !net.checks.contains(&(self.id, player)) {
            return Licence::Unknown;
        }
        match net.accounts.get(&player) {
            Some(account) if account.apps.contains(&app) => Licence::Owned,
            Some(_) => Licence::NotOwned,
            None => Licence::Unknown,
        }
    }

    fn find_items(&mut self, words: &str, page: u32) -> SteamResult<()> {
        const PAGE: usize = 50;
        let mut net = self.net.net();
        let words = words.to_lowercase();
        let all: Vec<WorkshopItem> = { net.workshop.iter() }
            .filter(|(i, _)| i.title.to_lowercase().contains(&words))
            .map(|(i, _)| i.clone())
            .collect();
        let total = all.len() as u32;
        let before = (page.max(1) as usize - 1) * PAGE;
        let items = all.into_iter().skip(before).take(PAGE).collect();
        net.tell(self.id, Event::Items(Some(ItemPage { items, total })));
        Ok(())
    }

    fn item_states(&mut self, items: &[u64]) -> Vec<ItemState> {
        let net = self.net.net();
        let mine = |i: &u64| {
            net.accounts
                .get(&self.id)
                .is_some_and(|a| a.items.contains(i))
        };
        let state = |i: &u64| {
            let there = net.workshop.iter().find(|(w, _)| w.id == *i);
            let folder = there.and_then(|(_, f)| f.clone()).filter(|_| mine(i));
            ItemState {
                item: *i,
                subscribed: mine(i),
                outdated: false,
                progress: (mine(i) && folder.is_none()).then_some((1, 4)),
                folder,
            }
        };
        items.iter().map(state).collect()
    }

    fn owns(&mut self, app: u32) -> Option<bool> {
        let net = self.net.net();
        Some(net.accounts.get(&self.id)?.apps.contains(&app))
    }

    fn achieve(&mut self, name: &str) -> SteamResult<bool> {
        if !self.net.net().achievements.iter().any(|a| a == name) {
            return Err(SteamError::Refused(name.to_owned()));
        }
        let mut new = false;
        self.net.change(self.id, |a| {
            new = a.records[0].achievements.insert(name.to_owned());
        });
        Ok(new)
    }

    fn add_to_number(&mut self, name: &str, amount: f32) -> SteamResult<()> {
        let kind = self.number_kind(name);
        let kind = kind.ok_or_else(|| SteamError::Refused(name.to_owned()))?;
        self.net.change(self.id, |a| {
            let number = a.records[0].numbers.entry(name.to_owned()).or_default();
            *number += match kind {
                NumberKind::Whole => amount.trunc(),
                NumberKind::Fraction => amount,
            };
        });
        Ok(())
    }

    fn store_numbers(&mut self) -> bool {
        let mut done = false;
        self.net.change(self.id, |a| {
            if !a.offline {
                a.records[1] = a.records[0].clone();
                done = true;
            }
        });
        done
    }

    fn achievements(&mut self) -> Option<Achievements> {
        let net = self.net.net();
        let own = &net.accounts.get(&self.id)?.records[0].achievements;
        let all = net.achievements.iter().cloned();
        let (held, open) = all.partition(|a| own.contains(a));
        Some(Achievements { held, open })
    }

    fn number_kind(&mut self, name: &str) -> Option<NumberKind> {
        self.net.net().numbers.get(name).copied()
    }

    fn subscribe(&mut self, item: u64, on: bool) -> SteamResult<()> {
        self.net.change(self.id, |a| {
            if on {
                a.items.insert(item);
            } else {
                a.items.remove(&item);
            }
        });
        Ok(())
    }

    fn listen(&mut self) -> SteamResult<()> {
        self.net.change(self.id, |a| a.listens = true);
        Ok(())
    }

    fn stop_listening(&mut self) {
        self.net.change(self.id, |a| a.listens = false);
    }

    fn connect(&mut self, player: SteamId) -> SteamResult<LinkId> {
        let mut net = self.net.net();
        let link = LinkId(net.number());
        let there = { net.accounts.get(&player) }.is_some_and(|a| a.listens && !a.cut_off);
        if !there {
            let change = LinkChange::Closed(CloseReason::TimedOut);
            net.tell(
                self.id,
                Event::Link {
                    link,
                    player,
                    change,
                },
            );
            return Ok(link);
        }
        let ends = Link {
            from: self.id,
            to: player,
            open: false,
        };
        net.links.insert(link, ends);
        let event = Event::Link {
            link,
            player: self.id,
            change: LinkChange::Wanted,
        };
        net.tell(player, event);
        Ok(link)
    }

    fn accept(&mut self, link: LinkId) -> bool {
        let mut net = self.net.net();
        let Some(ends) = net.links.get_mut(&link).filter(|l| l.to == self.id) else {
            return false;
        };
        ends.open = true;
        let from = ends.from;
        let event = Event::Link {
            link,
            player: self.id,
            change: LinkChange::Open,
        };
        net.tell(from, event);
        true
    }

    fn close(&mut self, link: LinkId) {
        let mut net = self.net.net();
        // Nobody hears it from somebody who is cut off.
        if { net.accounts.get(&self.id) }.is_none_or(|a| a.cut_off) {
            return;
        }
        let other = net.other(link, self.id);
        if net.links.remove(&link).is_some()
            && let Some(other) = other
        {
            let event = Event::Link {
                link,
                player: self.id,
                change: LinkChange::Closed(CloseReason::Closed),
            };
            net.tell(other, event);
        }
    }

    fn send(&mut self, link: LinkId, bytes: &[u8], reliable: bool) -> bool {
        let mut net = self.net.net();
        let Some(other) = net.other(link, self.id) else {
            return false;
        };
        if !reliable {
            net.unreliable += 1;
            if !net.unreliable.is_multiple_of(net.lose + 1) {
                return true;
            }
        }
        let away = |id| net.accounts.get(id).is_none_or(|a: &Account| a.cut_off);
        if away(&self.id) || away(&other) {
            return true;
        }
        if let Some(account) = net.accounts.get_mut(&other) {
            account.arrived.push_back((link, bytes.to_vec()));
        }
        true
    }

    fn receive(&mut self) -> Vec<(LinkId, Vec<u8>)> {
        let mut net = self.net.net();
        let Net {
            accounts, links, ..
        } = &mut *net;
        let Some(account) = accounts.get_mut(&self.id).filter(|a| !a.cut_off) else {
            return Vec::new();
        };
        // What comes before the connection is accepted waits, as Steam keeps it.
        let mut waiting = VecDeque::new();
        let mut out = Vec::new();
        for (link, bytes) in account.arrived.drain(..) {
            if links.get(&link).is_some_and(|l| !l.open) {
                waiting.push_back((link, bytes));
            } else {
                out.push((link, bytes));
            }
        }
        account.arrived = waiting;
        out
    }

    fn create_lobby(&mut self, _members: i32) -> SteamResult<()> {
        let mut net = self.net.net();
        let id = LobbyId(u64::from(net.number()));
        let lobby = FakeLobby {
            owner: Some(self.id),
            members: HashSet::from([self.id]),
            ..FakeLobby::default()
        };
        net.lobbies.push((id, lobby));
        net.tell(self.id, Event::LobbyCreated(Some(id)));
        Ok(())
    }

    fn show_lobby(&mut self, lobby: LobbyId, public: bool) {
        self.lobby(lobby, |l| l.public = public);
    }

    fn set_lobby_value(&mut self, lobby: LobbyId, key: &str, value: &str) {
        self.lobby(lobby, |l| l.values.insert(key.to_owned(), value.to_owned()));
    }

    fn lobby_value(&mut self, lobby: LobbyId, key: &str) -> String {
        let value = self.lobby(lobby, |l| l.values.get(key).cloned());
        value.flatten().unwrap_or_default()
    }

    fn lobby_owner(&mut self, lobby: LobbyId) -> Option<SteamId> {
        self.lobby(lobby, |l| l.owner).flatten()
    }

    fn join_lobby(&mut self, lobby: LobbyId) -> SteamResult<()> {
        let me = self.id;
        let inside = self.lobby(lobby, |l| l.members.insert(me)).is_some();
        let event = Event::LobbyEntered { lobby, inside };
        self.net.net().tell(me, event);
        Ok(())
    }

    fn leave_lobby(&mut self, lobby: LobbyId) {
        let me = self.id;
        self.lobby(lobby, |l| l.members.remove(&me));
        self.net
            .net()
            .lobbies
            .retain(|(_, l)| !l.members.is_empty());
    }

    fn find_lobbies(&mut self, seen: &[String]) -> SteamResult<()> {
        let mut net = self.net.net();
        let new = |l: &FakeLobby| {
            let owner = l.values.get("lobbyowner");
            l.public && owner.is_some_and(|o| !o.is_empty() && !seen.contains(o))
        };
        let lobbies = { net.lobbies.iter() }
            .filter(|(_, l)| new(l))
            .map(|(id, _)| *id)
            .take(50)
            .collect();
        net.tell(self.id, Event::Lobbies(lobbies));
        Ok(())
    }

    fn find_servers(&mut self) -> SteamResult<()> {
        let mut net = self.net.net();
        for (server, _) in net.servers.clone() {
            net.tell(self.id, Event::Server(server));
        }
        net.tell(self.id, Event::ServersDone);
        Ok(())
    }

    fn server_values(&mut self, server: SocketAddrV4) -> SteamResult<()> {
        let mut net = self.net.net();
        let at = |s: &ListedServer| SocketAddrV4::new(*s.address.ip(), s.query_port);
        let known = net.servers.iter().find(|(s, _)| at(s) == server);
        let values = known.map(|(_, values)| values.clone());
        net.tell(self.id, Event::ServerValues { server, values });
        Ok(())
    }

    fn ping_location(&mut self) -> Option<String> {
        Some(format!("near {}", self.id))
    }

    fn ping_to(&mut self, location: &str) -> Option<u32> {
        location.starts_with("near ").then_some(40)
    }

    fn friends(&mut self) -> Vec<Friend> {
        let net = self.net.net();
        let Some(account) = net.accounts.get(&self.id) else {
            return Vec::new();
        };
        let friend = |id: &SteamId| {
            let account = net.accounts.get(id)?;
            let said = |key: &str| {
                let value = account.presence.iter().find(|(k, _)| k == key);
                value.map(|(_, v)| v.clone()).unwrap_or_default()
            };
            Some(Friend {
                id: *id,
                name: account.name.clone(),
                online: !account.cut_off,
                playing: crate::Playing::ThisGame,
                status: said("status"),
                server: said("servername"),
                connect: said("connect"),
            })
        };
        account.friends.iter().filter_map(friend).collect()
    }

    fn set_presence(&mut self, values: &[(String, String)]) {
        self.net.change(self.id, |a| a.presence = values.to_vec());
    }

    fn invite(&mut self, friend: SteamId, line: &str) -> bool {
        let event = Event::Invited {
            friend: self.id,
            line: line.to_owned(),
        };
        self.net.net().tell(friend, event);
        true
    }

    fn publish(&mut self, fields: &ServerFields, values: &[(String, String)]) -> SteamResult<()> {
        let mut net = self.net.net();
        net.servers.retain(|(s, _)| s.name != fields.name);
        let server = ListedServer {
            address: SocketAddrV4::new([192, 0, 2, 1].into(), 27015),
            query_port: 27016,
            name: fields.name.clone(),
            password: fields.password,
            players: 0,
            max_players: fields.max_players,
            responded: true,
        };
        net.servers.push((server, values.iter().cloned().collect()));
        Ok(())
    }
}
