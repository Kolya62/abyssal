// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The bytes of Steam's structs in both packings, made by hand from their description.

use super::*;

/// Puts a struct together: each part with the number of bytes it is aligned to.
fn made(pack: usize, parts: &[(usize, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (align, bytes) in parts {
        out.resize(out.len().next_multiple_of((*align).min(pack)), 0xEE);
        out.extend_from_slice(bytes);
    }
    out
}

const PLAYER: SteamId = SteamId(76_561_197_960_265_999);
const OTHER: SteamId = SteamId(76_561_197_960_266_111);

#[test]
fn a_checked_ticket_names_player_and_owner() {
    for pack in [4, 8] {
        // Ids are not aligned, so nothing is between the parts in either packing.
        let bytes = made(
            1,
            &[
                (1, &PLAYER.0.to_ne_bytes()),
                (4, &0i32.to_ne_bytes()),
                (1, &OTHER.0.to_ne_bytes()),
            ],
        );
        assert_eq!(bytes.len(), 20);
        assert_eq!(
            callback(callback::TICKET_CHECKED, &bytes, pack),
            Some(Callback::Event(Event::Checked {
                player: PLAYER,
                owner: OTHER,
                valid: true
            }))
        );
        let mut refused = bytes.clone();
        refused[8] = 8;
        let read = callback(callback::TICKET_CHECKED, &refused, pack);
        assert!(matches!(
            read,
            Some(Callback::Event(Event::Checked { valid: false, .. }))
        ));
        assert_eq!(callback(callback::TICKET_CHECKED, &bytes[..19], pack), None);
    }
}

#[test]
fn a_lobby_is_found_behind_the_packing() {
    for (pack, size) in [(4, 12), (8, 16)] {
        let parts: [(usize, &[u8]); 2] = [(4, &1i32.to_ne_bytes()), (8, &77u64.to_ne_bytes())];
        let bytes = made(pack, &parts);
        assert_eq!(bytes.len(), size);
        assert_eq!(
            callback(callback::LOBBY_CREATED, &bytes, pack),
            Some(Callback::Event(Event::LobbyCreated(Some(LobbyId(77)))))
        );
        let failed = made(pack, &[(4, &2i32.to_ne_bytes()), (8, &0u64.to_ne_bytes())]);
        assert_eq!(
            callback(callback::LOBBY_CREATED, &failed, pack),
            Some(Callback::Event(Event::LobbyCreated(None)))
        );
        let entered = made(
            pack,
            &[
                (8, &77u64.to_ne_bytes()),
                (4, &0u32.to_ne_bytes()),
                (1, &[0]),
                (4, &1u32.to_ne_bytes()),
            ],
        );
        assert_eq!(
            callback(callback::LOBBY_ENTERED, &entered, pack),
            Some(Callback::Event(Event::LobbyEntered {
                lobby: LobbyId(77),
                inside: true
            }))
        );
    }
}

/// A connection's callback: who, on which listener, its state and the reason of its end.
fn link(pack: usize, listener: u32, state: i32, code: i32) -> Vec<u8> {
    let mut description = Vec::new();
    description.extend_from_slice(&identity(TicketFor::Player(PLAYER)));
    description.extend_from_slice(&0u64.to_ne_bytes());
    description.extend_from_slice(&listener.to_ne_bytes());
    description.extend_from_slice(&[0; 18 + 2 + 4 + 4]);
    description.extend_from_slice(&state.to_ne_bytes());
    description.extend_from_slice(&code.to_ne_bytes());
    description.resize(696, 0);
    made(
        pack,
        &[
            (4, &42u32.to_ne_bytes()),
            (8, &description),
            (4, &1i32.to_ne_bytes()),
        ],
    )
}

#[test]
fn connections_change() {
    for (pack, size) in [(4, 704), (8, 708)] {
        assert_eq!(link(pack, 0, 0, 0).len(), size);
        let read = |listener, state, code| match callback(
            callback::LINK_CHANGED,
            &link(pack, listener, state, code),
            pack,
        ) {
            Some(Callback::Event(Event::Link {
                link: LinkId(42),
                player: PLAYER,
                change,
            })) => Some(change),
            None => None,
            other => panic!("{other:?}"),
        };
        assert_eq!(read(9, 1, 0), Some(LinkChange::Wanted));
        // The player's own attempt.
        assert_eq!(read(0, 1, 0), None);
        assert_eq!(read(9, 2, 0), None);
        assert_eq!(read(0, 3, 0), Some(LinkChange::Open));
        let closed = |reason| Some(LinkChange::Closed(reason));
        assert_eq!(read(0, 4, 1000), closed(CloseReason::Closed));
        assert_eq!(read(0, 5, 4001), closed(CloseReason::TimedOut));
        assert_eq!(read(0, 5, 5008), closed(CloseReason::Failed));
        assert_eq!(read(0, 0, 0), None);
    }
}

#[test]
fn a_call_and_a_line_are_read() {
    for pack in [4, 8] {
        let call = made(
            pack,
            &[
                (8, &5u64.to_ne_bytes()),
                (4, &513i32.to_ne_bytes()),
                (4, &12u32.to_ne_bytes()),
            ],
        );
        assert_eq!(
            callback(callback::CALL_COMPLETED, &call, pack),
            Some(Callback::Call {
                call: 5,
                kind: 513,
                size: 12
            })
        );
        let mut line = PLAYER.0.to_ne_bytes().to_vec();
        line.extend_from_slice(b"+connect_lobby 7");
        line.resize(264, 0);
        assert_eq!(
            callback(callback::JOIN_LINE, &line, pack),
            Some(Callback::Event(Event::JoinLine(
                "+connect_lobby 7".to_owned()
            )))
        );
    }
    assert_eq!(callback(9999, &[], 4), None);
}

#[test]
fn an_identity_is_an_account_or_an_address() {
    let account = identity(TicketFor::Player(PLAYER));
    assert_eq!(account[..8], [16, 0, 0, 0, 8, 0, 0, 0]);
    assert_eq!(identity_player(&account), Some(PLAYER));
    assert!(account[16..].iter().all(|b| *b == 0));

    let address = SocketAddr::from(([10, 1, 2, 3], 27015));
    let address = identity(TicketFor::Address(address));
    assert_eq!(address[..8], [1, 0, 0, 0, 18, 0, 0, 0]);
    assert_eq!(
        address[8..24],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 10, 1, 2, 3]
    );
    assert_eq!(address[24..26], 27015u16.to_ne_bytes());
    assert_eq!(identity_player(&address), None);
}

#[test]
fn an_entry_of_the_server_list_is_read() {
    let mut name = b"Deep blue".to_vec();
    name.resize(64, 0);
    let bytes = made(
        4,
        &[
            (2, &27015u16.to_ne_bytes()),
            (2, &27016u16.to_ne_bytes()),
            (4, &u32::from(Ipv4Addr::new(192, 0, 2, 7)).to_ne_bytes()),
            (4, &30i32.to_ne_bytes()),
            (1, &[1, 0]),
            (1, &[0; 32 + 32 + 64]),
            (4, &602_960u32.to_ne_bytes()),
            (4, &3i32.to_ne_bytes()),
            (4, &16i32.to_ne_bytes()),
            (4, &0i32.to_ne_bytes()),
            (1, &[1, 0]),
            (4, &0u32.to_ne_bytes()),
            (4, &0i32.to_ne_bytes()),
            (1, &name),
            (1, &[0; 128]),
            (1, &[0; 8]),
        ],
    );
    assert_eq!(bytes.len(), SERVER_ITEM);
    let server = listed_server(&bytes).unwrap();
    assert_eq!(server.address, "192.0.2.7:27015".parse().unwrap());
    assert_eq!(
        (server.query_port, server.name.as_str()),
        (27016, "Deep blue")
    );
    assert_eq!((server.players, server.max_players), (3, 16));
    assert!(server.password && server.responded);
    assert_eq!(listed_server(&bytes[..200]), None);
}

#[test]
fn texts_have_no_zero_within() {
    assert_eq!(c_text("a\0b").as_bytes(), b"ab");
    assert_eq!(text(b"ab\0cd"), "ab");
    assert_eq!(text(b"ab"), "ab");
}

#[test]
fn an_item_of_the_workshop_is_read() {
    fn fixed(text: &str, size: usize) -> Vec<u8> {
        let mut out = text.as_bytes().to_vec();
        out.resize(size, 0);
        out
    }
    let number = |n: u32| n.to_ne_bytes();
    let (title, about) = (fixed("Slow Things", 129), fixed("A [b]snail[/b]", 8000));
    let (tags, name, url) = (fixed("Monster, item", 1025), fixed("", 260), fixed("", 256));
    let item = |pack: usize, result: u32, banned: u8| {
        made(
            pack,
            &[
                (8, &77u64.to_ne_bytes()),
                (4, &number(result)),
                (4, &number(0)),
                (4, &number(602_960)),
                (4, &number(602_960)),
                (1, &title),
                (1, &about),
                (8, &PLAYER.0.to_ne_bytes()),
                (4, &number(1)),
                (4, &number(1_700_000_000)),
                (4, &number(0)),
                (4, &number(0)),
                (1, &[banned, 1, 0]),
                (1, &tags),
                (8, &5u64.to_ne_bytes()),
                (8, &6u64.to_ne_bytes()),
                (1, &name),
                (4, &number(2_048)),
                (4, &number(0)),
                (1, &url),
                (4, &number(9)),
                (4, &number(2)),
                (4, &0.8f32.to_ne_bytes()),
                (4, &number(0)),
                (8, &4_096u64.to_ne_bytes()),
            ],
        )
    };
    for pack in [4, 8] {
        let mut bytes = item(pack, 1, 0);
        // The library gets more room than it needs.
        bytes.resize(ITEM, 0);
        let read = workshop_item(&bytes, pack).expect("an item");
        assert_eq!((read.id, read.title.as_str()), (77, "Slow Things"));
        assert_eq!(read.description, "A [b]snail[/b]");
        assert_eq!(read.tags, ["Monster", "item"]);
        assert_eq!((read.updated, read.size), (1_700_000_000, 4_096));
        assert_eq!(read.votes, (9, 2));
        assert_eq!(workshop_item(&item(pack, 9, 0), pack), None);
        assert_eq!(workshop_item(&item(pack, 1, 1), pack), None);
        assert_eq!(workshop_item(&bytes[..400], pack), None);

        let done = made(
            pack,
            &[
                (8, &3u64.to_ne_bytes()),
                (4, &number(1)),
                (4, &number(2)),
                (4, &number(40)),
                (1, &[0]),
            ],
        );
        let found = |search, count, total| {
            Some(Callback::ItemsFound {
                search,
                count,
                total,
            })
        };
        assert_eq!(
            callback(callback::ITEMS_FOUND, &done, pack),
            found(3, 2, 40)
        );
    }
}
