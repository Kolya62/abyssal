// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `Networking`, the players and the chat, as scripts see them (`docs/specs/lua-mods.md` §9).
//! What is sent is in [`crate::network`].

use abyssal_lua::{Args, Error, KeptId};
use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::chat::ChatMessageType;
use abyssal_net::error::NetResult;
use abyssal_net::rights::flags_of;
use abyssal_net::round_scripts::{ScriptClient, ScriptLine, ScriptNews, ScriptWishes};
use abyssal_sim::EntityId;
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::scripting::{self, Target};
use bevy_ecs::prelude::World;

use super::engine::{Scripts, run, with_machine};
use super::things::Thing;
use super::{Game, Machine, Result, Stage, Value, Values};
use crate::network::{Message, Network};

/// `Networking`
pub(super) const NETWORK: &str = "Barotrauma.LuaCsNetworking";
/// `Game.Client`: this machine as a client.
pub(super) const OWN: &str = "Barotrauma.Networking.GameClient";
/// `Game.Server`
pub(super) const SERVER: &str = "Barotrauma.Networking.GameServer";
/// `Game.ChatBox`
pub(super) const CHAT_BOX: &str = "Barotrauma.ChatBox";
/// `ChatMessage`
pub(super) const CHAT_MESSAGE: &str = "Barotrauma.Networking.ChatMessage";

/// What can be called of a message.
pub(super) const MESSAGE_METHODS: &[&str] = &[
    "PeekByte",
    "ReadBoolean",
    "ReadByte",
    "ReadColorR8G8B8",
    "ReadColorR8G8B8A8",
    "ReadDouble",
    "ReadIdentifier",
    "ReadInt16",
    "ReadInt32",
    "ReadInt64",
    "ReadPadBits",
    "ReadRangedInteger",
    "ReadRangedSingle",
    "ReadSingle",
    "ReadString",
    "ReadUInt16",
    "ReadUInt32",
    "ReadUInt64",
    "ReadVariableUInt32",
    "WriteBoolean",
    "WriteByte",
    "WriteColorR8G8B8",
    "WriteColorR8G8B8A8",
    "WriteDouble",
    "WriteIdentifier",
    "WriteInt16",
    "WriteInt32",
    "WriteInt64",
    "WritePadBits",
    "WriteRangedInteger",
    "WriteRangedSingle",
    "WriteSingle",
    "WriteString",
    "WriteUInt16",
    "WriteUInt32",
    "WriteUInt64",
    "WriteVariableUInt32",
];

/// What can be called of a player.
pub(super) const CLIENT_METHODS: &[&str] = &["HasPermission", "SetClientCharacter"];

fn network(world: &World) -> Option<&Network<KeptId>> {
    world.get_resource::<Scripts>().map(|s| &s.network)
}

fn with_network<R>(world: &mut World, act: impl FnOnce(&mut Network<KeptId>) -> R) -> Result<R> {
    match world.get_resource_mut::<Scripts>() {
        Some(mut scripts) => Ok(act(&mut scripts.network)),
        None => Err(Error::new("the scripts have ended")),
    }
}

// --- players ---

fn client(world: &World, id: u8) -> Option<&ScriptClient> {
    network(world)?.client(id)
}

fn character(world: &World, id: Option<EntityId>) -> Value {
    let entity = id.and_then(|id| world.get_resource::<EntityIndex>()?.get(id));
    entity.map(Thing::character).into()
}

/// All players, as a list.
fn everybody(vm: &mut Machine, world: &World) -> Value {
    let clients = network(world).map_or(&[][..], Network::clients);
    vm.list(clients.iter().map(|c| Thing::Client(c.id).into()))
        .into()
}

/// `client.Name`; nobody who has left has anything but their number.
pub(super) fn client_field(world: &World, id: u8, name: &str) -> Option<Value> {
    let c = client(world, id);
    let flag = |of: fn(&ScriptClient) -> bool| Value::Bool(c.is_some_and(of));
    Some(match name {
        "Name" => Value::text(c.map_or("", |c| c.name.as_str())),
        "SessionId" | "ID" => f64::from(id).into(),
        "Character" => character(world, c.and_then(|c| c.character)),
        "CharacterID" => f64::from(
            c.and_then(|c| c.character)
                .map_or(0, |character| character.0),
        )
        .into(),
        "Connection" => Thing::Connection(id).into(),
        "InGame" => flag(|c| c.in_game),
        "SpectateOnly" => flag(|c| c.spectates),
        "IsOwner" | "IsServerOwner" => flag(|c| c.owner),
        "Ping" => c.map_or(0.0, |c| f64::from(c.ping)).into(),
        _ => return None,
    })
}

/// Whether a player may do what a value of `ClientPermissions` says.
fn may(world: &World, id: Option<u8>, what: &Value) -> bool {
    let name = match what {
        Value::Object(Thing::Identifier(name)) => name.to_string(),
        other => other.string().map(|s| s.to_string()).unwrap_or_default(),
    };
    let rights = id.and_then(|id| client(world, id)).map(|c| c.rights);
    flags_of(&name).is_some_and(|what| rights.is_some_and(|r| r & what == what))
}

/// `client.HasPermission(…)`
pub(super) fn call_client(
    cx: &mut Stage<'_>,
    id: u8,
    method: &str,
    a: &Args<'_, Game>,
) -> Result<Values> {
    match method {
        "HasPermission" => Ok(vec![may(cx.world, Some(id), &a.get(0)).into()]),
        _ => {
            let character = match a.get(0) {
                Value::Object(Thing::Target(Target::Character(e))) => scripting::id_of(cx.world, e),
                _ => None,
            };
            with_network(cx.world, |n| n.wishes.control.push((id, character)))?;
            Ok(Vec::new())
        }
    }
}

// --- messages ---

/// `message.LengthBits`
pub(super) fn message_field(message: &Message, name: &str) -> Option<Value> {
    let (length, at) = message.bits();
    Some(match name {
        "LengthBits" => (length as f64).into(),
        "LengthBytes" => (length.div_ceil(8) as f64).into(),
        "BitPosition" => (at as f64).into(),
        "BytePosition" => ((at / 8) as f64).into(),
        _ => return None,
    })
}

/// The least and the greatest value of a number in as few bits as possible.
fn range(a: &Args<'_, Game>, first: usize) -> Result<[i32; 2]> {
    let (min, max) = (a.number(first)? as i32, a.number(first + 1)? as i32);
    if min > max {
        return Err(Error::new(format!("no number is between {min} and {max}")));
    }
    Ok([min, max])
}

fn bits(value: f64) -> Result<u32> {
    if !(1.0..=32.0).contains(&value) {
        return Err(Error::new(format!("{value} bits are not possible")));
    }
    Ok(value as u32)
}

/// `message.WriteString(…)`, `message.ReadString()`
pub(super) fn call_message(message: &Message, method: &str, a: &Args<'_, Game>) -> Result<Values> {
    if method.starts_with("Write") {
        write(message, method, a)?;
        return Ok(Vec::new());
    }
    let read = |act: &dyn Fn(&mut BitReader<'_>) -> NetResult<Value>| match message.read(|r| act(r))
    {
        Some(Ok(Value::Nil)) => Ok(Vec::new()),
        Some(Ok(value)) => Ok(vec![value]),
        Some(Err(error)) => Err(Error::new(format!("{method}: {error}"))),
        None => Err(Error::new(format!("{method}: this message is to be sent"))),
    };
    // Lua has one kind of numbers: those with more than 53 bits lose the last ones, as in LuaCs.
    match method {
        "PeekByte" => read(&|r| Ok(f64::from(r.peek_byte()?).into())),
        "ReadBoolean" => read(&|r| Ok(r.read_bool()?.into())),
        "ReadByte" => read(&|r| Ok(f64::from(r.read_byte()?).into())),
        "ReadColorR8G8B8" => read(&|r| Ok(Thing::Color(r.read_color_rgb()?).into())),
        "ReadColorR8G8B8A8" => read(&|r| Ok(Thing::Color(r.read_color_rgba()?).into())),
        "ReadDouble" => read(&|r| Ok(r.read_f64()?.into())),
        "ReadIdentifier" => read(&|r| Ok(Thing::identifier(&r.read_string()?).into())),
        "ReadInt16" => read(&|r| Ok(f64::from(r.read_i16()?).into())),
        "ReadInt32" => read(&|r| Ok(f64::from(r.read_i32()?).into())),
        "ReadInt64" => read(&|r| Ok((r.read_i64()? as f64).into())),
        "ReadRangedInteger" => {
            let [min, max] = range(a, 0)?;
            read(&|r| Ok(f64::from(r.read_ranged_i32(min, max)?).into()))
        }
        "ReadRangedSingle" => {
            let (min, max) = (a.number(0)? as f32, a.number(1)? as f32);
            let bits = bits(a.number(2)?)?;
            read(&|r| Ok(f64::from(r.read_ranged_f32(min, max, bits)?).into()))
        }
        "ReadSingle" => read(&|r| Ok(f64::from(r.read_f32()?).into())),
        "ReadString" => read(&|r| Ok(Value::text(&r.read_string()?))),
        "ReadUInt16" => read(&|r| Ok(f64::from(r.read_u16()?).into())),
        "ReadUInt32" => read(&|r| Ok(f64::from(r.read_u32()?).into())),
        "ReadUInt64" => read(&|r| Ok((r.read_u64()? as f64).into())),
        "ReadVariableUInt32" => read(&|r| Ok(f64::from(r.read_var_u32()).into())),
        _ => read(&|r| {
            r.read_pad_bits();
            Ok(Value::Nil)
        }),
    }
}

fn write(message: &Message, method: &str, a: &Args<'_, Game>) -> Result<()> {
    let put = |act: &dyn Fn(&mut BitWriter)| {
        { message.write(|w| act(w)) }
            .ok_or_else(|| Error::new(format!("{method}: this message has come to be read")))
    };
    let color = || match a.get(0) {
        Value::Object(Thing::Color(color)) => Ok(color),
        other => Err(Error::argument(1, "WriteColor", "Color", &other)),
    };
    // Numbers out of range are clamped, as in Rust's `as`.
    match method {
        "WriteBoolean" => {
            let value = a.get(0).truthy();
            put(&|w| w.write_bool(value))
        }
        "WriteColorR8G8B8" => {
            let [r, g, b, _] = color()?;
            put(&|w| w.write_color_rgb(r, g, b))
        }
        "WriteColorR8G8B8A8" => {
            let [r, g, b, a] = color()?;
            put(&|w| w.write_color_rgba(r, g, b, a))
        }
        "WriteString" | "WriteIdentifier" => {
            let text = match a.get(0) {
                Value::Object(Thing::Identifier(text) | Thing::Text(text)) => text,
                _ => a.text(0)?,
            };
            put(&|w| w.write_string(text.as_str()))
        }
        "WritePadBits" => put(&BitWriter::write_pad_bits),
        "WriteRangedInteger" => {
            let (value, [min, max]) = (a.number(0)? as i32, range(a, 1)?);
            put(&|w| w.write_ranged_i32(value.clamp(min, max), min, max))
        }
        "WriteRangedSingle" => {
            let value = a.number(0)? as f32;
            let (min, max) = (a.number(1)? as f32, a.number(2)? as f32);
            let bits = bits(a.number(3)?)?;
            put(&|w| w.write_ranged_f32(value, min, max, bits))
        }
        _ => {
            let value = a.number(0)?;
            put(&|w| match method {
                "WriteByte" => w.write_byte(value as u8),
                "WriteDouble" => w.write_f64(value),
                "WriteInt16" => w.write_i16(value as i16),
                "WriteInt32" => w.write_i32(value as i32),
                "WriteInt64" => w.write_i64(value as i64),
                "WriteUInt16" => w.write_u16(value as u16),
                "WriteUInt32" => w.write_u32(value as u32),
                "WriteUInt64" => w.write_u64(value as u64),
                "WriteVariableUInt32" => w.write_var_u32(value as u32),
                _ => w.write_f32(value as f32),
            })
        }
    }
}

// --- what belongs to types ---

/// `Networking.Start`, `Game.Client.MyClient`
pub(super) fn field(
    vm: &mut Machine,
    world: &World,
    of: &'static str,
    name: &str,
) -> Option<Value> {
    let me = || network(world).and_then(Network::me);
    let method = |list: &[&'static str]| {
        let method = list.iter().find(|m| **m == name)?;
        Some(Thing::Type(of).method(method))
    };
    match of {
        NETWORK => method(&["CreateEntityEvent", "Receive", "Send", "Start"]),
        CHAT_BOX => method(&["AddMessage"]),
        CHAT_MESSAGE => method(&["Create"]),
        "Barotrauma.Networking.Client" => match name {
            "ClientList" => Some(everybody(vm, world)),
            _ => None,
        },
        OWN => match name {
            "MyClient" => Some(me().map(Thing::Client).into()),
            "ConnectedClients" => Some(everybody(vm, world)),
            "HasPermission" | "SendConsoleCommand" => {
                method(&["HasPermission", "SendConsoleCommand"])
            }
            _ => client_field(world, me()?, name),
        },
        SERVER => match name {
            "ConnectedClients" => Some(everybody(vm, world)),
            "OwnerConnection" => {
                let mut clients = network(world)?.clients().iter();
                let owner = clients.find(|c| c.owner).map(|c| Thing::Connection(c.id));
                Some(owner.into())
            }
            _ => method(&[
                "SendChatMessage",
                "SendConsoleMessage",
                "SendDirectChatMessage",
            ]),
        },
        _ => None,
    }
}

/// `Game.Client` and what else depends on which side this is.
pub(super) fn game_field(world: &World, name: &str) -> Option<Value> {
    let settings = &world.get_resource::<Scripts>()?.settings;
    Some(match name {
        "Client" => {
            let client = settings.multiplayer && !settings.server;
            client.then_some(Thing::Type(OWN)).into()
        }
        "Server" => settings.server.then_some(Thing::Type(SERVER)).into(),
        "ChatBox" => (!settings.server).then_some(Thing::Type(CHAT_BOX)).into(),
        "SendMessage" => Thing::Type(super::globals::GAME).method("SendMessage"),
        "SendDirectChatMessage" => {
            Thing::Type(super::globals::GAME).method("SendDirectChatMessage")
        }
        _ => return None,
    })
}

/// Whom a message goes to: a client or its connection.
fn receiver(value: &Value) -> Option<u8> {
    match value {
        Value::Object(Thing::Client(id) | Thing::Connection(id)) => Some(*id),
        _ => None,
    }
}

fn kind_of(value: &Value) -> Option<ChatMessageType> {
    let name = match value {
        Value::Object(Thing::Identifier(name)) => name.to_string(),
        other => return ChatMessageType::from_i32(other.number()? as i32).ok(),
    };
    (0..=ChatMessageType::MAX_INDEX)
        .filter_map(|i| ChatMessageType::from_i32(i).ok())
        .find(|kind| format!("{kind:?}").eq_ignore_ascii_case(&name))
}

/// A line from what `ChatMessage.Create` has made, which a script may have changed.
fn line(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    message: &Value,
    to: Option<u8>,
) -> Result<ScriptLine> {
    let Value::Table(table) = message else {
        return Err(Error::argument(
            1,
            "SendDirectChatMessage",
            "ChatMessage",
            message,
        ));
    };
    let mut text = |name: &str| {
        let value = vm.field(*table, name);
        if value.is_nil() {
            return Ok(String::new());
        }
        vm.text(cx, &value).map(|t| t.to_string())
    };
    let (sender, text) = (text("SenderName")?, text("Text")?);
    Ok(ScriptLine {
        sender,
        text,
        kind: kind_of(&vm.field(*table, "Type")).unwrap_or(ChatMessageType::Default),
        color: match vm.field(*table, "Color") {
            Value::Object(Thing::Color(color)) => Some(color),
            _ => None,
        },
        to,
    })
}

/// `Networking.Send(…)`, `Game.SendMessage(…)`; `None` if it is none of these.
pub(super) fn call(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    of: &'static str,
    method: &'static str,
    a: &Args<'_, Game>,
) -> Option<Result<Values>> {
    let done = match (of, method) {
        (NETWORK, "Start") => {
            let name = match a.get(0) {
                // One without a name could be anything of the game's own protocol.
                Value::Nil => return Some(Err(Error::new("a message needs a name"))),
                _ => a.text(0),
            };
            return Some(name.map(|n| vec![Thing::Message(Message::new(n.as_str())).into()]));
        }
        (NETWORK, "Send") => send(cx, a),
        (NETWORK, "Receive") => receive(vm, cx, a),
        // The server notices itself what scripts have changed and tells the clients.
        (NETWORK, _) => Ok(()),
        (CHAT_MESSAGE, _) => return Some(create_line(vm, a)),
        (OWN, "HasPermission") => {
            let me = network(cx.world).and_then(Network::me);
            return Some(Ok(vec![may(cx.world, me, &a.get(0)).into()]));
        }
        (OWN, _) => a.text(0).and_then(|command| {
            with_network(cx.world, |n| n.wishes.commands.push(command.to_string()))
        }),
        (CHAT_BOX, _) => line(vm, cx, &a.get(0), None).and_then(|l| say(cx, l)),
        (_, "SendMessage" | "SendChatMessage" | "SendDirectChatMessage" | "SendConsoleMessage") => {
            spoken(vm, cx, method, a).and_then(|l| say(cx, l))
        }
        _ => return None,
    };
    Some(done.map(|()| Vec::new()))
}

fn say(cx: &mut Stage<'_>, line: ScriptLine) -> Result<()> {
    with_network(cx.world, |n| n.wishes.lines.push(line))
}

/// The line of one of the functions that write into the chat.
fn spoken(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    method: &str,
    a: &Args<'_, Game>,
) -> Result<ScriptLine> {
    if let first @ Value::Table(_) = &a.get(0) {
        return line(vm, cx, first, receiver(&a.get(1)));
    }
    let mut text = |i: usize| vm.text(cx, &a.get(i)).map(|t| t.to_string());
    let plain = |sender, text, kind, to| ScriptLine {
        sender,
        text,
        kind,
        color: None,
        to,
    };
    Ok(match method {
        // The name of who says it, the text, their character, the kind, who gets it.
        "SendDirectChatMessage" => {
            let kind = kind_of(&a.get(3)).unwrap_or(ChatMessageType::Private);
            plain(text(0)?, text(1)?, kind, receiver(&a.get(4)))
        }
        // The text and who gets it.
        "SendConsoleMessage" => plain(
            String::new(),
            text(0)?,
            ChatMessageType::Console,
            receiver(&a.get(1)),
        ),
        // The text and the kind, for everybody.
        _ => {
            let kind = kind_of(&a.get(1)).unwrap_or(ChatMessageType::Server);
            plain(String::new(), text(0)?, kind, None)
        }
    })
}

/// `ChatMessage.Create(sender, text, kind, character)`: a table scripts may change.
fn create_line(vm: &mut Machine, a: &Args<'_, Game>) -> Result<Values> {
    let table = vm.new_table();
    for (i, name) in ["SenderName", "Text", "Type", "SenderCharacter"]
        .into_iter()
        .enumerate()
    {
        vm.set(table, name, a.get(i));
    }
    Ok(vec![table.into()])
}

fn send(cx: &mut Stage<'_>, a: &Args<'_, Game>) -> Result<()> {
    let first = a.get(0);
    let Value::Object(Thing::Message(message)) = &first else {
        return Err(Error::argument(1, "Send", "message", &first));
    };
    let server = { cx.world.get_resource::<Scripts>() }.is_some_and(|s| s.settings.server);
    // On a server the second argument is who gets it, then comes how it is sent.
    let to = server.then(|| receiver(&a.get(1))).flatten();
    let how = a.get(if server { 2 } else { 1 });
    let reliable = match how {
        Value::Nil => true,
        Value::Object(Thing::Identifier(name)) => name.as_str().eq_ignore_ascii_case("Reliable"),
        other => other.number() != Some(0.0),
    };
    if with_network(cx.world, |n| n.send(message, to, reliable))? {
        Ok(())
    } else {
        Err(Error::new("Send: this message has come to be read"))
    }
}

fn receive(vm: &mut Machine, cx: &mut Stage<'_>, a: &Args<'_, Game>) -> Result<()> {
    let (name, function) = (a.text(0)?, a.get(1));
    if !matches!(function, Value::Function(_) | Value::Native(_)) {
        return Err(Error::argument(2, "Receive", "function", &function));
    }
    let function = vm.keep(function);
    if let Some(before) = with_network(cx.world, |n| n.listen(name.as_str(), function))? {
        vm.release(before);
    }
    Ok(())
}

/// Tells the scripts who is there and what has come, and returns what they want of the session.
pub fn exchange(world: &mut World, news: ScriptNews) -> ScriptWishes {
    let came = match world.get_resource_mut::<Scripts>() {
        Some(mut scripts) => scripts.network.take_news(news),
        None => return ScriptWishes::default(),
    };
    with_machine(world, |vm, cx| {
        for (from, message) in came {
            let Some(function) = network(cx.world).and_then(|n| n.receiver(&message.name)) else {
                tracing::debug!("no script listens to '{}'", message.name);
                continue;
            };
            let args = vec![
                Thing::Message(Message::come(&message)).into(),
                from.map(Thing::Client).into(),
            ];
            run(vm, cx, function, args);
        }
    });
    { world.get_resource_mut::<Scripts>() }
        .map(|mut s| std::mem::take(&mut s.network.wishes))
        .unwrap_or_default()
}
