// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Messages between the scripts of mods on a server and on its clients.
//!
//! Rules: `docs/specs/lua-mods.md` §9. Only the envelope is known here: what a script writes into
//! its message is its own business. Nothing here sends anything; the functions give the bytes.

use std::collections::HashMap;

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::headers::{ClientPacketHeader, ServerPacketHeader};

/// The first byte of what a client's scripts send: the number after the game's own headers.
pub const CLIENT_HEADER: u8 = ClientPacketHeader::PluginCustom as u8 + 1;
/// The first byte of what a server's scripts send.
pub const SERVER_HEADER: u8 = ServerPacketHeader::PluginCustom as u8 + 1;

/// The second byte, both ways: a message with the number of its name.
const BY_NUMBER: u8 = 0;
/// The second byte, both ways: a message with its name.
const BY_NAME: u8 = 1;
/// From a client: it wants a number for a name.
const WANT_NUMBER: u8 = 2;
/// From a client: it wants all numbers.
const WANT_ALL: u8 = 3;
/// From the server: numbers and their names.
const NUMBERS: u8 = 2;

/// How many new names one client may have registered.
const NAMES_PER_CLIENT: u16 = 1000;
/// The longest name a peer may have registered, in bytes. LuaCs has no such limit; without one a
/// client could fill the server's memory.
const LONGEST_NAME: usize = 1024;
/// How many messages with numbers a client does not know yet it keeps.
const EARLY_MESSAGES: usize = 1000;

/// A message of a script that has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptMessage {
    /// The name the scripts have given it.
    pub name: String,
    payload: Vec<u8>,
    /// Where the script's own part begins, in bits.
    at: usize,
}

impl ScriptMessage {
    /// Reads what the script has written.
    #[must_use]
    pub fn reader(&self) -> BitReader<'_> {
        let mut r = BitReader::new(&self.payload);
        r.set_bit_position(self.at);
        r
    }

    /// The script's own part, which always begins at a whole byte.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        self.payload.get(self.at / 8..).unwrap_or_default()
    }
}

/// Begins a message; the script writes the rest.
fn start(header: u8, number: Option<u16>, name: &str) -> BitWriter {
    let mut w = BitWriter::new();
    w.write_byte(header);
    if let Some(number) = number {
        w.write_byte(BY_NUMBER);
        w.write_u16(number);
    } else {
        w.write_byte(BY_NAME);
        w.write_string(name);
    }
    w
}

/// A reader behind the header, whose second byte is returned.
fn open(payload: &[u8]) -> NetResult<(u8, BitReader<'_>)> {
    let mut r = BitReader::new(payload);
    r.read_byte()?;
    Ok((r.read_byte()?, r))
}

/// What a server does about a message of a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Nothing.
    Nothing,
    /// Its scripts get this.
    Message(ScriptMessage),
    /// Every client gets these bytes: a new number.
    TellAll(Vec<u8>),
    /// The sender gets these bytes: all numbers.
    Answer(Vec<u8>),
}

/// The names of a server, which alone gives them numbers.
#[derive(Debug, Default)]
pub struct ServerNames {
    /// The name with number `n` is at `n - 1`.
    names: Vec<String>,
    numbers: HashMap<String, u16>,
    /// How many new names each client has asked for.
    asked: HashMap<String, u16>,
}

impl ServerNames {
    /// A script of the server listens to `name`. Every client gets the returned bytes, if any.
    pub fn listen(&mut self, name: &str) -> Option<Vec<u8>> {
        if self.numbers.contains_key(name) {
            return None;
        }
        let number = u16::try_from(self.names.len() + 1).ok()?;
        self.names.push(name.to_owned());
        self.numbers.insert(name.to_owned(), number);
        Some(Self::tell(&[(number, name)]))
    }

    /// Begins a message to clients.
    #[must_use]
    pub fn start(&self, name: &str) -> BitWriter {
        start(SERVER_HEADER, self.numbers.get(name).copied(), name)
    }

    /// Reads a message of a client whose first byte is [`CLIENT_HEADER`]. `who` tells clients
    /// apart, also after they have come back.
    pub fn read(&mut self, payload: Vec<u8>, who: &str) -> NetResult<Heard> {
        let (what, mut r) = open(&payload)?;
        let name = match what {
            BY_NUMBER => {
                let number = usize::from(r.read_u16()?);
                match number.checked_sub(1).and_then(|n| self.names.get(n)) {
                    Some(name) => name.clone(),
                    None => {
                        tracing::debug!("a script message with the unknown number {number}");
                        return Ok(Heard::Nothing);
                    }
                }
            }
            BY_NAME => r.read_string()?,
            WANT_NUMBER => {
                let name = r.read_string()?;
                return Ok(self
                    .asked_for(&name, who)
                    .map_or(Heard::Nothing, Heard::TellAll));
            }
            WANT_ALL => {
                let all: Vec<_> = (1..).zip(self.names.iter().map(String::as_str)).collect();
                return Ok(Heard::Answer(Self::tell(&all)));
            }
            other => return Err(unknown(other)),
        };
        let at = r.bit_position();
        Ok(Heard::Message(ScriptMessage { name, payload, at }))
    }

    fn asked_for(&mut self, name: &str, who: &str) -> Option<Vec<u8>> {
        if self.numbers.contains_key(name) {
            return None;
        }
        let asked = self.asked.entry(who.to_owned()).or_default();
        if name.len() > LONGEST_NAME || *asked >= NAMES_PER_CLIENT {
            tracing::debug!("a client registers too many or too long names of script messages");
            return None;
        }
        *asked += 1;
        self.listen(name)
    }

    fn tell(names: &[(u16, &str)]) -> Vec<u8> {
        let mut w = BitWriter::new();
        w.write_byte(SERVER_HEADER);
        w.write_byte(NUMBERS);
        // There are never more numbers than fit.
        w.write_u16(names.len() as u16);
        for (number, name) in names {
            w.write_u16(*number);
            w.write_string(name);
        }
        w.finish()
    }
}

/// The names a client has heard of.
#[derive(Debug, Default)]
pub struct ClientNames {
    names: HashMap<u16, String>,
    numbers: HashMap<String, u16>,
    /// Messages whose number is not known yet, in the order they came.
    early: Vec<(u16, Vec<u8>, usize)>,
}

impl ClientNames {
    /// What a client sends when it has joined: it wants all numbers.
    #[must_use]
    pub fn sync() -> Vec<u8> {
        vec![CLIENT_HEADER, WANT_ALL]
    }

    /// A script listens to `name`: the server gets the returned bytes, if any.
    #[must_use]
    pub fn listen(&self, name: &str) -> Option<Vec<u8>> {
        if self.numbers.contains_key(name) {
            return None;
        }
        let mut w = BitWriter::new();
        w.write_byte(CLIENT_HEADER);
        w.write_byte(WANT_NUMBER);
        w.write_string(name);
        Some(w.finish())
    }

    /// Begins a message to the server.
    #[must_use]
    pub fn start(&self, name: &str) -> BitWriter {
        start(CLIENT_HEADER, self.numbers.get(name).copied(), name)
    }

    /// Reads a message of the server whose first byte is [`SERVER_HEADER`]: what the scripts get.
    pub fn read(&mut self, payload: Vec<u8>) -> NetResult<Vec<ScriptMessage>> {
        let (what, mut r) = open(&payload)?;
        let name = match what {
            BY_NUMBER => {
                let number = r.read_u16()?;
                let Some(name) = self.names.get(&number) else {
                    let at = r.bit_position();
                    if self.early.len() < EARLY_MESSAGES {
                        self.early.push((number, payload, at));
                    }
                    return Ok(Vec::new());
                };
                name.clone()
            }
            BY_NAME => r.read_string()?,
            NUMBERS => {
                for _ in 0..r.read_u16()? {
                    let number = r.read_u16()?;
                    let name = r.read_string()?;
                    self.numbers.insert(name.clone(), number);
                    self.names.insert(number, name);
                }
                return Ok(self.now_known());
            }
            other => return Err(unknown(other)),
        };
        let at = r.bit_position();
        Ok(vec![ScriptMessage { name, payload, at }])
    }

    /// The kept messages whose numbers are known now.
    fn now_known(&mut self) -> Vec<ScriptMessage> {
        let mut known = Vec::new();
        for (number, payload, at) in std::mem::take(&mut self.early) {
            match self.names.get(&number) {
                Some(name) => known.push(ScriptMessage {
                    name: name.clone(),
                    payload,
                    at,
                }),
                None => self.early.push((number, payload, at)),
            }
        }
        known
    }
}

fn unknown(what: u8) -> NetError {
    NetError::Malformed(format!("a script message of the unknown kind {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(heard: Heard) -> ScriptMessage {
        match heard {
            Heard::Message(m) => m,
            other => panic!("no message but {other:?}"),
        }
    }

    #[test]
    fn headers_follow_the_games_own() {
        assert_eq!((CLIENT_HEADER, SERVER_HEADER), (29, 34));
        assert!(ClientPacketHeader::from_u8(CLIENT_HEADER).is_err());
        assert!(ServerPacketHeader::from_u8(SERVER_HEADER).is_err());
    }

    #[test]
    fn bytes_are_those_of_the_format() {
        let mut server = ServerNames::default();
        // One number: 1 is "ab".
        let told = server.listen("ab").expect("a new name");
        assert_eq!(told, [34, 2, 1, 0, 1, 0, 2, b'a', b'b']);
        assert_eq!(server.listen("ab"), None);
        assert_eq!(server.start("ab").finish(), [34, 0, 1, 0]);
        assert_eq!(server.start("c").finish(), [34, 1, 1, b'c']);
        let client = ClientNames::default();
        assert_eq!(ClientNames::sync(), [29, 3]);
        assert_eq!(client.listen("c"), Some(vec![29, 2, 1, b'c']));
        assert_eq!(client.start("c").finish(), [29, 1, 1, b'c']);
    }

    #[test]
    fn a_message_goes_both_ways() {
        let (mut server, mut client) = (ServerNames::default(), ClientNames::default());
        // By name, as long as the client knows no number.
        let mut w = client.start("hello");
        w.write_bool(true);
        w.write_i32(-7);
        let heard = message(server.read(w.finish(), "a").expect("fine"));
        let mut r = heard.reader();
        assert_eq!(heard.name, "hello");
        assert!(r.read_bool().expect("a flag"));
        assert_eq!(r.read_i32().expect("a number"), -7);
        // By number, once it does.
        server.listen("hello");
        let all = match server.read(ClientNames::sync(), "a").expect("fine") {
            Heard::Answer(all) => all,
            other => panic!("{other:?}"),
        };
        assert!(client.read(all).expect("fine").is_empty());
        assert_eq!(client.listen("hello"), None);
        let sent = client.start("hello").finish();
        assert_eq!(sent, [29, 0, 1, 0]);
        assert_eq!(message(server.read(sent, "a").expect("fine")).name, "hello");
        let mut w = server.start("hello");
        w.write_string("back");
        let got = client.read(w.finish()).expect("fine");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].reader().read_string().expect("text"), "back");
        assert_eq!(got[0].body(), [4, b'b', b'a', b'c', b'k']);
    }

    #[test]
    fn messages_wait_for_their_numbers() {
        let (mut server, mut client) = (ServerNames::default(), ClientNames::default());
        let first = server.listen("one").expect("new");
        let second = server.listen("two").expect("new");
        for (name, value) in [("two", 1), ("one", 2), ("two", 3)] {
            let mut w = server.start(name);
            w.write_byte(value);
            assert!(client.read(w.finish()).expect("fine").is_empty());
        }
        let values = |got: Vec<ScriptMessage>| -> Vec<u8> {
            got.iter()
                .map(|m| m.reader().read_byte().unwrap())
                .collect()
        };
        assert_eq!(values(client.read(second).expect("fine")), [1, 3]);
        assert_eq!(values(client.read(first).expect("fine")), [2]);
    }

    #[test]
    fn a_client_registers_only_so_many_names() {
        let mut server = ServerNames::default();
        let client = ClientNames::default();
        let ask = |server: &mut ServerNames, name: &str, who: &str| {
            server
                .read(client.listen(name).expect("new"), who)
                .expect("fine")
        };
        for n in 0..NAMES_PER_CLIENT {
            assert!(matches!(
                ask(&mut server, &format!("n{n}"), "a"),
                Heard::TellAll(_)
            ));
        }
        assert_eq!(ask(&mut server, "more", "a"), Heard::Nothing);
        assert!(matches!(ask(&mut server, "more", "b"), Heard::TellAll(_)));
        assert_eq!(
            ask(&mut server, &"x".repeat(LONGEST_NAME + 1), "b"),
            Heard::Nothing
        );
    }

    #[test]
    fn broken_messages_are_refused() {
        let mut server = ServerNames::default();
        let mut client = ClientNames::default();
        for broken in [
            vec![],
            vec![29],
            vec![29, 0, 1],
            vec![29, 1, 9, b'a'],
            vec![29, 9],
        ] {
            assert!(server.read(broken.clone(), "a").is_err(), "{broken:?}");
            assert!(client.read(broken.clone()).is_err(), "{broken:?}");
        }
        assert!(client.read(vec![34, 2, 5, 0, 1, 0]).is_err());
        assert_eq!(
            server.read(vec![29, 0, 7, 0], "a").expect("fine"),
            Heard::Nothing
        );
    }
}
