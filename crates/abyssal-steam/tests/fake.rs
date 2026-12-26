// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Steam layer above the library, with the network in memory for Steam.

#![cfg(feature = "fake")]

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use abyssal_steam::fake::FakeNetwork;
use abyssal_steam::{
    Answer, CloseReason, Found, ListedServer, News, NumberKind, Refusal, Relay, RelayEvent, State,
    Steam, SteamError, SteamId, TicketFor, Worker, WorkshopItem,
};

const HOST: SteamId = SteamId(76_561_197_960_265_999);
const GUEST: SteamId = SteamId(76_561_197_960_266_111);
const OTHER: SteamId = SteamId(76_561_197_960_266_222);
const DLC: u32 = 77;

struct Player {
    steam: Steam,
    worker: Worker,
}

impl Player {
    fn new(net: &FakeNetwork, id: SteamId, name: &str) -> Self {
        let (steam, worker) = Steam::by_hand(Box::new(net.account(id, name)));
        Self { steam, worker }
    }
}

fn turn(players: &mut [&mut Player]) {
    for _ in 0..3 {
        for player in players.iter_mut() {
            player.worker.turn();
        }
    }
}

fn answer<T>(answer: &Answer<T>) -> T {
    answer.poll().expect("no answer yet").expect("no Steam")
}

fn events(relay: &Relay) -> Vec<RelayEvent> {
    std::iter::from_fn(|| relay.poll().expect("no Steam")).collect()
}

fn two() -> (FakeNetwork, Player, Player) {
    let net = FakeNetwork::new();
    let (host, guest) = (
        Player::new(&net, HOST, "Ann"),
        Player::new(&net, GUEST, "Bo"),
    );
    (net, host, guest)
}

#[test]
fn a_ticket_is_checked_and_taken_back() {
    let (net, mut host, mut guest) = two();
    assert_eq!(guest.steam.me().map(|me| me.name).as_deref(), Some("Bo"));
    let request = guest.steam.ticket(TicketFor::Player(HOST));
    assert!(request.poll().is_none());
    turn(&mut [&mut guest]);
    let ticket = request.poll().unwrap().unwrap();

    let checks = [
        (GUEST, ticket.bytes().to_vec(), vec![]),
        // Somebody else shows it, or it is changed.
        (OTHER, ticket.bytes().to_vec(), vec![]),
        (GUEST, vec![1, 2, 3], vec![]),
    ];
    let checks = checks.map(|(id, bytes, apps)| host.steam.check(id, bytes, apps));
    turn(&mut [&mut host]);
    let [good, others, changed] = checks.map(|c| answer(&c));
    assert_eq!(good.unwrap().owner, GUEST);
    assert_eq!(others, Err(Refusal::Ticket));
    assert_eq!(changed, Err(Refusal::Ticket));
    assert!(net.is_checked(HOST, GUEST));
    // Who is refused is not checked any longer.
    assert!(!net.is_checked(HOST, OTHER));
    host.steam.end_check(GUEST);
    turn(&mut [&mut host]);
    assert!(!net.is_checked(HOST, GUEST));

    let bytes = ticket.bytes().to_vec();
    drop(ticket);
    turn(&mut [&mut guest]);
    assert_eq!(net.tickets(), 0);
    let late = host.steam.check(GUEST, bytes, vec![]);
    turn(&mut [&mut host]);
    assert_eq!(answer(&late), Err(Refusal::Ticket));
}

#[test]
fn licences_and_borrowed_copies() {
    let (net, mut host, mut guest) = two();
    net.lend(GUEST, OTHER);
    let ask = |host: &mut Player, guest: &mut Player| {
        let request = guest.steam.ticket(TicketFor::Player(HOST));
        turn(&mut [guest]);
        let ticket = request.poll().unwrap().unwrap();
        let check = host.steam.check(GUEST, ticket.bytes().to_vec(), vec![DLC]);
        turn(&mut [host]);
        answer(&check)
    };
    assert_eq!(ask(&mut host, &mut guest), Err(Refusal::Licence));
    assert!(!net.is_checked(HOST, GUEST));
    net.give(GUEST, DLC);
    assert_eq!(ask(&mut host, &mut guest).unwrap().owner, OTHER);
}

#[test]
fn messages_go_both_ways_in_order() {
    let (net, mut host, mut guest) = two();
    let listening = host.steam.listen();
    turn(&mut [&mut host]);
    let relay = guest.steam.connect(HOST);
    // Before the connection stands.
    relay.send(HOST, vec![1], true);
    relay.send(HOST, vec![2], true);
    turn(&mut [&mut guest, &mut host]);
    let message = |bytes: &[u8]| RelayEvent::Message(GUEST, bytes.to_vec());
    assert_eq!(
        events(&listening),
        [RelayEvent::Opened(GUEST), message(&[1]), message(&[2])]
    );
    listening.send(GUEST, vec![3], true);
    turn(&mut [&mut host, &mut guest]);
    assert_eq!(events(&relay), [RelayEvent::Message(HOST, vec![3])]);

    net.lose(1);
    for k in 0..4 {
        relay.send(HOST, vec![k], false);
    }
    turn(&mut [&mut guest, &mut host]);
    assert_eq!(events(&listening).len(), 2);

    // What was sent last still arrives.
    relay.send(HOST, vec![9], true);
    drop(relay);
    turn(&mut [&mut guest, &mut host]);
    let end = RelayEvent::Closed(GUEST, CloseReason::Closed);
    assert_eq!(events(&listening), [message(&[9]), end]);
}

#[test]
fn a_second_connection_replaces_the_first() {
    let (_net, mut host, mut guest) = two();
    let listening = host.steam.listen();
    turn(&mut [&mut host]);
    let _first = guest.steam.connect(HOST);
    turn(&mut [&mut guest, &mut host]);
    let second = guest.steam.connect(HOST);
    second.send(HOST, vec![5], true);
    turn(&mut [&mut guest, &mut host]);
    let opened = RelayEvent::Opened(GUEST);
    let closed = RelayEvent::Closed(GUEST, CloseReason::Closed);
    let message = RelayEvent::Message(GUEST, vec![5]);
    assert_eq!(
        events(&listening),
        [opened.clone(), closed, opened, message]
    );
}

#[test]
fn nobody_answers_and_steam_goes() {
    let (net, mut host, mut guest) = two();
    let relay = guest.steam.connect(HOST);
    turn(&mut [&mut guest]);
    let nobody = RelayEvent::Closed(HOST, CloseReason::TimedOut);
    assert_eq!(events(&relay), [nobody]);

    let listening = host.steam.listen();
    turn(&mut [&mut host]);
    let relay = guest.steam.connect(HOST);
    turn(&mut [&mut guest, &mut host]);
    net.break_links(GUEST, CloseReason::Failed);
    turn(&mut [&mut guest, &mut host]);
    assert_eq!(
        events(&relay),
        [RelayEvent::Closed(HOST, CloseReason::Failed)]
    );
    assert_eq!(events(&listening).len(), 2);

    net.cut_off(HOST, true);
    turn(&mut [&mut host]);
    assert_eq!(host.steam.state(), State::Running(None));
    let Player { steam, worker } = host;
    drop(worker);
    assert!(matches!(steam.state(), State::Off(_)));
    assert!(matches!(listening.poll(), Err(SteamError::Unavailable(_))));
    let friends = steam.friends();
    assert!(matches!(
        friends.poll(),
        Some(Err(SteamError::Unavailable(_)))
    ));
}

fn found(list: &Receiver<Found>) -> Vec<Found> {
    list.try_iter().collect()
}

#[test]
fn a_lobby_is_told_found_and_entered() {
    let (net, mut host, mut guest) = two();
    let mut lobby = host.steam.open_lobby(26);
    let value = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    lobby.tell(true, vec![value("servername", "Deep")]);
    turn(&mut [&mut host]);
    let (public, values) = net.lobby_of(HOST).unwrap();
    assert!(public);
    assert_eq!(values["lobbyowner"], "STEAM_1:1:135");
    assert!(values["steampinglocation"].starts_with("near "));

    let list = guest.steam.find();
    turn(&mut [&mut guest]);
    let all = found(&list);
    let [Found::ServersDone, Found::LobbiesDone] = &all[1..] else {
        // The two kinds end independently of each other.
        panic!("{all:?}");
    };
    let Found::Lobby {
        lobby: id,
        values,
        ping: Some(40),
    } = &all[0]
    else {
        panic!("{all:?}");
    };
    assert_eq!(values["servername"], "Deep");

    let entered = guest.steam.enter_lobby(*id);
    turn(&mut [&mut guest]);
    assert_eq!(answer(&entered), Some((HOST, "Deep".to_owned())));

    lobby.tell(false, vec![value("servername", "Deeper")]);
    turn(&mut [&mut host]);
    let (public, values) = net.lobby_of(HOST).unwrap();
    assert!(!public && values["servername"] == "Deeper");
    let list = guest.steam.find();
    turn(&mut [&mut guest]);
    assert!(
        !found(&list)
            .iter()
            .any(|f| matches!(f, Found::Lobby { .. }))
    );

    // The lobby is left when the server ends and when the player leaves it.
    drop(lobby);
    guest.steam.set_presence(Vec::new());
    turn(&mut [&mut host, &mut guest]);
    assert!(net.lobby_of(HOST).is_none());
}

#[test]
fn listed_servers_come_with_their_values() {
    let (net, _host, mut guest) = two();
    for k in 0..45u8 {
        let server = ListedServer {
            address: format!("192.0.2.{}:27015", k + 1).parse().unwrap(),
            query_port: 27016,
            name: format!("Server {k}"),
            password: k == 3,
            players: 1,
            max_players: 16,
            responded: k != 7,
        };
        net.list_server(server, HashMap::from([("k".to_owned(), k.to_string())]));
    }
    let list = guest.steam.find();
    let mut all = Vec::new();
    for _ in 0..5 {
        turn(&mut [&mut guest]);
        all.extend(found(&list));
    }
    let servers = { all.iter() }.filter_map(|f| match f {
        Found::Server { server, values } => Some((server, values)),
        _ => None,
    });
    let servers: Vec<_> = servers.collect();
    assert_eq!(servers.len(), 44);
    for (server, values) in servers {
        assert_eq!(server.name, format!("Server {}", values["k"]));
    }
    let ends = |f: &Found| matches!(f, Found::ServersDone);
    assert_eq!(all.iter().filter(|f| ends(f)).count(), 1);
}

#[test]
fn friends_see_and_invite_each_other() {
    let (net, mut host, mut guest) = two();
    net.befriend(HOST, GUEST);
    let line = "-connect \"Deep\" STEAM_1:1:135".to_owned();
    let presence = vec![("connect".to_owned(), line.clone())];
    host.steam.set_presence(presence);
    let news = guest.steam.news();
    host.steam.invite(GUEST, line.clone());
    let friends = guest.steam.friends();
    turn(&mut [&mut host, &mut guest]);
    let friends = answer(&friends);
    assert_eq!((friends.len(), friends[0].connect.as_str()), (1, &*line));
    let invited = News::Invited { friend: HOST, line };
    assert_eq!(news.try_iter().collect::<Vec<_>>(), [invited]);
}

#[test]
fn the_thread_ends_with_the_last_handle() {
    let net = FakeNetwork::new();
    let account = net.account(HOST, "Ann");
    let steam = Steam::start(move || Ok(Box::new(account)));
    let request = steam.ticket(TicketFor::Player(GUEST));
    let wait = |done: &dyn Fn() -> bool| {
        for _ in 0..2000 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it takes too long");
    };
    let ticket = std::cell::RefCell::new(None);
    wait(&|| {
        *ticket.borrow_mut() = request.poll();
        ticket.borrow().is_some()
    });
    assert_eq!(net.tickets(), 1);
    // It ends although somebody still holds a handle, a request and a ticket: a program that exits
    // while the library runs falls over the library's threads.
    let other = steam.clone();
    assert!(steam.end(Duration::from_secs(10)));
    assert!(matches!(other.state(), State::Off(_)));
    let late = other.ticket(TicketFor::Player(GUEST));
    assert!(
        !matches!(late.poll(), Some(Ok(_))),
        "nothing works after that"
    );
    drop((request, ticket, other));
    assert_eq!(net.tickets(), 0);

    let none = Steam::start(|| Err(SteamError::Unavailable("no library".to_owned())));
    wait(&|| none.state() == State::Off("no library".to_owned()));
    assert!(none.me().is_none());
}

#[test]
fn items_are_found_and_subscribed_to() {
    let (net, _, mut guest) = two();
    for (id, title) in [(1, "Big Snail"), (2, "Small Snail"), (3, "A Lamp")] {
        let item = WorkshopItem {
            id,
            title: title.to_owned(),
            ..WorkshopItem::default()
        };
        let folder = (id != 2).then(|| format!("/items/{id}").into());
        net.add_item(item, folder);
    }
    // Of two searches at once the later one is made after the first.
    let all = guest.steam.find_items(String::new(), 1);
    let lost = guest.steam.find_items("lamp".to_owned(), 1);
    let snails = guest.steam.find_items("snail".to_owned(), 1);
    turn(&mut [&mut guest]);
    assert_eq!(answer(&all).map(|p| (p.items.len(), p.total)), Some((3, 3)));
    assert!(
        matches!(lost.poll(), Some(Err(_))),
        "nobody needs it any more"
    );
    let snails = answer(&snails).expect("items");
    let titles: Vec<&str> = snails.items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["Big Snail", "Small Snail"]);

    guest.steam.subscribe(1, true);
    guest.steam.subscribe(2, true);
    let states = guest.steam.item_states(vec![1, 2, 3]);
    turn(&mut [&mut guest]);
    let states = answer(&states);
    assert_eq!(
        states[0].folder.as_deref(),
        Some(std::path::Path::new("/items/1"))
    );
    assert_eq!(
        (states[1].progress, states[1].folder.is_none()),
        (Some((1, 4)), true)
    );
    assert!(!states[2].subscribed && states[2].folder.is_none());
    guest.steam.subscribe(1, false);
    let state = guest.steam.item_states(vec![1]);
    turn(&mut [&mut guest]);
    assert!(!answer(&state)[0].subscribed);
}

#[test]
fn achievements_and_numbers_reach_steam() {
    let (net, _, mut guest) = two();
    net.set_records(
        &["healcrit", "killclown"],
        &[
            ("kmstraveled", NumberKind::Fraction),
            ("monsterskilled", NumberKind::Whole),
        ],
    );
    let earn = |guest: &Player, name: &str| guest.steam.achieve(name.to_owned());
    let add = |guest: &Player, name: &str, by| guest.steam.add_to_number(name.to_owned(), by);
    earn(&guest, "healcrit");
    earn(&guest, "nosuchthing");
    add(&guest, "nosuchnumber", 1.0);
    turn(&mut [&mut guest]);
    let has = net.records(GUEST);
    assert_eq!(Vec::from_iter(has.achievements), ["healcrit"]);
    assert!(has.numbers.is_empty());

    // Numbers wait until they are stored.
    add(&guest, "kmstraveled", 1.5);
    add(&guest, "kmstraveled", 0.25);
    add(&guest, "monsterskilled", 1.0);
    turn(&mut [&mut guest]);
    assert!(net.records(GUEST).numbers.is_empty());
    guest.steam.store_numbers();
    turn(&mut [&mut guest]);
    let numbers = Vec::from_iter(net.records(GUEST).numbers);
    let wanted = [("kmstraveled", 1.75), ("monsterskilled", 1.0)];
    assert_eq!(numbers, wanted.map(|(n, v)| (n.to_owned(), v)));

    // What could not be sent goes with the next that can.
    net.set_offline(GUEST, true);
    earn(&guest, "killclown");
    turn(&mut [&mut guest]);
    assert_eq!(net.records(GUEST).achievements.len(), 1);
    net.set_offline(GUEST, false);
    guest.steam.store_numbers();
    turn(&mut [&mut guest]);
    assert_eq!(net.records(GUEST).achievements.len(), 2);

    let all = guest.steam.achievements();
    let kinds = { guest.steam }.number_kinds(vec!["monsterskilled".into(), "x".into()]);
    guest.worker.turn();
    let all = answer(&all).expect("achievements");
    assert_eq!((all.held.len(), all.open.len()), (2, 0));
    assert_eq!(answer(&kinds), [Some(NumberKind::Whole), None]);
}

#[test]
fn what_is_left_is_stored_when_steam_ends() {
    let net = FakeNetwork::new();
    net.set_records(&[], &[("hoursineditor", NumberKind::Fraction)]);
    let backend = net.account(GUEST, "Bo");
    let steam = Steam::start(move || Ok(Box::new(backend)));
    steam.add_to_number("hoursineditor".to_owned(), 0.5);
    assert!(steam.end(Duration::from_secs(5)));
    assert_eq!(net.records(GUEST).numbers["hoursineditor"], 0.5);
}
