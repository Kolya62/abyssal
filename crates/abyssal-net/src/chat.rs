// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The chat-message segment of a lobby / in-game update.
//!
//! Rules: `docs/specs/net-ingame-framing.md` ("The chat-message segment"). A chat message rides as
//! one segment of an update (`net-serialize.md` "Segment tables", `update.rs`), written to the main
//! message after the segment table's `start_new_segment`. The client→server and server→client
//! layouts differ. A message of the kind [`ChatMessageType::Order`] carries an order besides
//! (`docs/specs/net-orders.md`).

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::orders::NetOrder;

/// What a chat line is, and how it is coloured and routed. Written as a ranged integer over
/// `0..=13` (the member count minus one). Values are the protocol's.
#[allow(missing_docs)] // The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ChatMessageType {
    Default = 0,
    Error = 1,
    Dead = 2,
    Server = 3,
    Radio = 4,
    Private = 5,
    Console = 6,
    MessageBox = 7,
    Order = 8,
    ServerLog = 9,
    ServerMessageBox = 10,
    ServerMessageBoxInGame = 11,
    Team = 12,
    BlockedBySpamFilter = 13,
}

impl ChatMessageType {
    /// The greatest value (`member count − 1`), the upper bound of the ranged integer.
    pub const MAX_INDEX: i32 = 13;

    /// The integer form.
    #[must_use]
    pub fn to_i32(self) -> i32 {
        self as i32
    }

    /// The type for a wire value, or `Malformed` if out of range.
    pub fn from_i32(value: i32) -> NetResult<Self> {
        match value {
            0 => Ok(Self::Default),
            1 => Ok(Self::Error),
            2 => Ok(Self::Dead),
            3 => Ok(Self::Server),
            4 => Ok(Self::Radio),
            5 => Ok(Self::Private),
            6 => Ok(Self::Console),
            7 => Ok(Self::MessageBox),
            8 => Ok(Self::Order),
            9 => Ok(Self::ServerLog),
            10 => Ok(Self::ServerMessageBox),
            11 => Ok(Self::ServerMessageBoxInGame),
            12 => Ok(Self::Team),
            13 => Ok(Self::BlockedBySpamFilter),
            _ => Err(NetError::Malformed(format!(
                "chat message type {value} out of range"
            ))),
        }
    }
}

/// Which chat channel the client typed into. Written as a ranged integer over `0..=2`.
#[allow(missing_docs)] // The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ChatMode {
    None = 0,
    Local = 1,
    Radio = 2,
}

impl ChatMode {
    /// The greatest value (`member count − 1`).
    pub const MAX_INDEX: i32 = 2;

    /// The integer form.
    #[must_use]
    pub fn to_i32(self) -> i32 {
        self as i32
    }

    /// The mode for a wire value, or `Malformed` if out of range.
    pub fn from_i32(value: i32) -> NetResult<Self> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Local),
            2 => Ok(Self::Radio),
            _ => Err(NetError::Malformed(format!(
                "chat mode {value} out of range"
            ))),
        }
    }
}

/// Why a player's connection state changed, attached to a server chat line. Written as a plain
/// **byte** (not a ranged integer).
#[allow(missing_docs)] // The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum PlayerConnectionChangeType {
    #[default]
    None = 0,
    Joined = 1,
    Kicked = 2,
    Disconnected = 3,
    Banned = 4,
}

impl PlayerConnectionChangeType {
    /// The byte form.
    #[must_use]
    pub fn to_u8(self) -> u8 {
        self as u8
    }

    /// The change type for a byte. An unknown value maps to `None`, matching the original's cast
    /// of an out-of-range byte (it does not validate the enum).
    #[must_use]
    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Joined,
            2 => Self::Kicked,
            3 => Self::Disconnected,
            4 => Self::Banned,
            _ => Self::None,
        }
    }
}

/// The greatest text length the server keeps (`ChatMessage.MaxLength`); longer text is truncated.
pub const MAX_TEXT_LENGTH: usize = 200;

/// A chat message as a client sends it to the server.
///
/// Layout after the segment's `start_new_segment`: `u16 net_state_id`, ranged `type` (`0..=13`),
/// ranged `mode` (`0..=2`), then `string text`, or the order for an order message, whose words the
/// server finds itself.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientChatMessage {
    /// The per-client sequence id of this message.
    pub net_state_id: u16,
    /// The message type; [`ChatMessageType::Order`] exactly with an `order`.
    pub kind: ChatMessageType,
    /// The channel the client typed into.
    pub mode: ChatMode,
    /// The message text; not sent with an order.
    pub text: String,
    /// The order.
    pub order: Option<NetOrder>,
}

impl ClientChatMessage {
    /// Writes the message to the main message stream. Fails if it is an order message without an
    /// order, or the other way round.
    pub fn write(&self, w: &mut BitWriter) -> NetResult<()> {
        let order = order_of(self.kind, self.order.as_ref())?;
        w.write_u16(self.net_state_id);
        w.write_ranged_i32(self.kind.to_i32(), 0, ChatMessageType::MAX_INDEX);
        w.write_ranged_i32(self.mode.to_i32(), 0, ChatMode::MAX_INDEX);
        match order {
            Some(order) => order.write(w),
            None => w.write_string(&self.text),
        }
        Ok(())
    }

    /// Reads the message from the main message stream.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let net_state_id = r.read_u16()?;
        let kind = ChatMessageType::from_i32(r.read_ranged_i32(0, ChatMessageType::MAX_INDEX)?)?;
        let mode = ChatMode::from_i32(r.read_ranged_i32(0, ChatMode::MAX_INDEX)?)?;
        let (text, order) = if kind == ChatMessageType::Order {
            (String::new(), Some(NetOrder::read(r)?))
        } else {
            (r.read_string()?, None)
        };
        Ok(Self {
            net_state_id,
            kind,
            mode,
            text,
            order,
        })
    }
}

/// The order of a message, which exactly the order messages have.
fn order_of(kind: ChatMessageType, order: Option<&NetOrder>) -> NetResult<Option<&NetOrder>> {
    if (kind == ChatMessageType::Order) == order.is_some() {
        Ok(order)
    } else {
        Err(NetError::Malformed(
            "an order without its message or a message without its order".to_owned(),
        ))
    }
}

/// A chat message as the server sends it to a client.
///
/// Layout after the segment's `start_new_segment`: `u16 net_state_id`, ranged `type` (`0..=13`),
/// `byte change_type`, `string text`, `string sender_name`, presence-prefixed `sender_client_id`,
/// presence-prefixed `sender_entity_id`, presence-prefixed `custom_color`, pad to the next byte,
/// and — only for [`ChatMessageType::ServerMessageBoxInGame`] — `string icon_style`. An order
/// message has no `change_type`, never a colour, and the order at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerChatMessage {
    /// The message sequence id.
    pub net_state_id: u16,
    /// The message type; [`ChatMessageType::Order`] exactly with an `order`.
    pub kind: ChatMessageType,
    /// Why a player's connection state changed (usually [`PlayerConnectionChangeType::None`]).
    pub change_type: PlayerConnectionChangeType,
    /// The message text (or a server-message key the client translates).
    pub text: String,
    /// The sender's display name.
    pub sender_name: String,
    /// The sender client's account id, else its session id, as a string; `None` if no client.
    pub sender_client_id: Option<String>,
    /// The sender entity's id, when the message has an in-game sender the client can resolve.
    pub sender_entity_id: Option<u16>,
    /// An explicit RGBA colour overriding the type's default colour.
    pub custom_color: Option<[u8; 4]>,
    /// The GUI style for a [`ChatMessageType::ServerMessageBoxInGame`] message; `None` otherwise.
    pub icon_style: Option<String>,
    /// The order.
    pub order: Option<NetOrder>,
}

impl ServerChatMessage {
    /// Writes the message to the main message stream. Fails if it is an order message without an
    /// order, or the other way round.
    pub fn write(&self, w: &mut BitWriter) -> NetResult<()> {
        let order = order_of(self.kind, self.order.as_ref())?;
        w.write_u16(self.net_state_id);
        w.write_ranged_i32(self.kind.to_i32(), 0, ChatMessageType::MAX_INDEX);
        if order.is_none() {
            w.write_byte(self.change_type.to_u8());
        }
        w.write_string(&self.text);
        w.write_string(&self.sender_name);

        match &self.sender_client_id {
            Some(id) => {
                w.write_bool(true);
                w.write_string(id);
            }
            None => w.write_bool(false),
        }
        match self.sender_entity_id {
            Some(id) => {
                w.write_bool(true);
                w.write_u16(id);
            }
            None => w.write_bool(false),
        }
        match self.custom_color.filter(|_| order.is_none()) {
            Some([r, g, b, a]) => {
                w.write_bool(true);
                w.write_color_rgba(r, g, b, a);
            }
            None => w.write_bool(false),
        }
        w.write_pad_bits();

        if self.kind == ChatMessageType::ServerMessageBoxInGame {
            w.write_string(self.icon_style.as_deref().unwrap_or(""));
        }
        if let Some(order) = order {
            order.write(w);
        }
        Ok(())
    }

    /// Reads the message from the main message stream.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let net_state_id = r.read_u16()?;
        let kind = ChatMessageType::from_i32(r.read_ranged_i32(0, ChatMessageType::MAX_INDEX)?)?;
        let change_type = if kind == ChatMessageType::Order {
            PlayerConnectionChangeType::None
        } else {
            PlayerConnectionChangeType::from_u8(r.read_byte()?)
        };
        let text = r.read_string()?;
        let sender_name = r.read_string()?;

        let sender_client_id = if r.read_bool()? {
            Some(r.read_string()?)
        } else {
            None
        };
        let sender_entity_id = if r.read_bool()? {
            Some(r.read_u16()?)
        } else {
            None
        };
        let custom_color = if r.read_bool()? {
            Some(r.read_color_rgba()?)
        } else {
            None
        };
        r.read_pad_bits();

        let icon_style = if kind == ChatMessageType::ServerMessageBoxInGame {
            Some(r.read_string()?)
        } else {
            None
        };
        let order = if kind == ChatMessageType::Order {
            Some(NetOrder::read(r)?)
        } else {
            None
        };

        Ok(Self {
            net_state_id,
            kind,
            change_type,
            text,
            sender_name,
            sender_client_id,
            sender_entity_id,
            custom_color,
            icon_style,
            order,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_type_and_mode_round_trip_every_value() {
        for v in 0..=ChatMessageType::MAX_INDEX {
            assert_eq!(ChatMessageType::from_i32(v).unwrap().to_i32(), v);
        }
        assert!(ChatMessageType::from_i32(14).is_err());
        assert!(ChatMessageType::from_i32(-1).is_err());
        for v in 0..=ChatMode::MAX_INDEX {
            assert_eq!(ChatMode::from_i32(v).unwrap().to_i32(), v);
        }
        assert!(ChatMode::from_i32(3).is_err());
    }

    #[test]
    fn connection_change_type_maps_unknown_to_none() {
        for v in 0u8..=4 {
            assert_eq!(PlayerConnectionChangeType::from_u8(v).to_u8(), v);
        }
        assert_eq!(
            PlayerConnectionChangeType::from_u8(200),
            PlayerConnectionChangeType::None
        );
    }

    #[test]
    fn client_chat_message_round_trips() {
        for (kind, mode, text) in [
            (ChatMessageType::Default, ChatMode::Local, "hello"),
            (ChatMessageType::Radio, ChatMode::Radio, ""),
            (ChatMessageType::Dead, ChatMode::None, "Привет — こんにちは"),
            (
                ChatMessageType::Private,
                ChatMode::Local,
                &"x".repeat(MAX_TEXT_LENGTH)[..],
            ),
        ] {
            let msg = ClientChatMessage {
                net_state_id: 0xBEEF,
                kind,
                mode,
                text: text.to_owned(),
                order: None,
            };
            let mut w = BitWriter::new();
            msg.write(&mut w).unwrap();
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            assert_eq!(ClientChatMessage::read(&mut r).unwrap(), msg);
        }
    }

    #[test]
    fn client_chat_type_uses_four_bits_and_mode_two() {
        // u16 id (16 bits) + type (4) + mode (2) + empty string (1 byte = 8 bits) = 30 bits -> 4 bytes.
        let msg = ClientChatMessage {
            net_state_id: 0,
            kind: ChatMessageType::Default,
            mode: ChatMode::None,
            text: String::new(),
            order: None,
        };
        let mut w = BitWriter::new();
        msg.write(&mut w).unwrap();
        assert_eq!(w.len_bits(), 16 + 4 + 2 + 8);
    }

    fn order() -> NetOrder {
        NetOrder {
            order: "wait".to_owned(),
            recipient: 12,
            target: 0,
            option: crate::orders::NetOrderOption::Index(255),
            priority: 3,
            place: crate::orders::NetOrderPlace::Entity,
            is_new: true,
        }
    }

    #[test]
    fn an_order_travels_in_its_own_message_only() {
        let msg = ClientChatMessage {
            net_state_id: 1,
            kind: ChatMessageType::Order,
            mode: ChatMode::None,
            text: String::new(),
            order: Some(order()),
        };
        let mut w = BitWriter::new();
        msg.write(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(ClientChatMessage::read(&mut r).unwrap(), msg);
        let bare = ClientChatMessage {
            order: None,
            ..msg.clone()
        };
        assert!(bare.write(&mut BitWriter::new()).is_err());
        let wrong = ClientChatMessage {
            kind: ChatMessageType::Default,
            ..msg
        };
        assert!(wrong.write(&mut BitWriter::new()).is_err());

        let msg = ServerChatMessage {
            net_state_id: 7,
            kind: ChatMessageType::Order,
            change_type: PlayerConnectionChangeType::None,
            text: "Wait here!".to_owned(),
            sender_name: "Ann".to_owned(),
            sender_client_id: Some("1".to_owned()),
            sender_entity_id: Some(5),
            custom_color: None,
            icon_style: None,
            order: Some(order()),
        };
        let mut w = BitWriter::new();
        msg.write(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(ServerChatMessage::read(&mut r).unwrap(), msg);
    }

    #[test]
    fn server_chat_message_round_trips_with_and_without_optional_fields() {
        let full = ServerChatMessage {
            net_state_id: 42,
            kind: ChatMessageType::Server,
            change_type: PlayerConnectionChangeType::Joined,
            text: "a player joined".to_owned(),
            sender_name: "Captain".to_owned(),
            sender_client_id: Some("STEAM_1:2:3".to_owned()),
            sender_entity_id: Some(0x1234),
            custom_color: Some([10, 20, 30, 40]),
            icon_style: None,
            order: None,
        };
        let bare = ServerChatMessage {
            net_state_id: 43,
            kind: ChatMessageType::Default,
            change_type: PlayerConnectionChangeType::None,
            text: "hi".to_owned(),
            sender_name: "Bob".to_owned(),
            sender_client_id: None,
            sender_entity_id: None,
            custom_color: None,
            icon_style: None,
            order: None,
        };
        for msg in [full, bare] {
            let mut w = BitWriter::new();
            msg.write(&mut w).unwrap();
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            assert_eq!(ServerChatMessage::read(&mut r).unwrap(), msg);
        }
    }

    #[test]
    fn server_message_box_in_game_carries_an_icon_style() {
        let msg = ServerChatMessage {
            net_state_id: 1,
            kind: ChatMessageType::ServerMessageBoxInGame,
            change_type: PlayerConnectionChangeType::None,
            text: "watch out".to_owned(),
            sender_name: String::new(),
            sender_client_id: None,
            sender_entity_id: None,
            custom_color: None,
            icon_style: Some("GUIStyleWarning".to_owned()),
            order: None,
        };
        let mut w = BitWriter::new();
        msg.write(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let got = ServerChatMessage::read(&mut r).unwrap();
        assert_eq!(got, msg);
        assert_eq!(got.icon_style.as_deref(), Some("GUIStyleWarning"));
    }
}
