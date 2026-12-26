// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scripts of a server and of a client talk to each other in the bytes that go over the network.
//!
//! Rules: `docs/specs/lua-mods.md` §9.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use abyssal_modding::lua::{self, Mod, Scripts, Settings};
use abyssal_net::chat::ChatMessageType;
use abyssal_net::client_session::permission;
use abyssal_net::round_scripts::{ScriptClient, ScriptNews, ScriptWishes};
use abyssal_net::script_messages::{ClientNames, Heard, ScriptMessage, ServerNames};
use bevy_ecs::prelude::World;

/// One side: a world with one mod.
struct Side {
    world: World,
    folder: PathBuf,
    clients: Vec<ScriptClient>,
    me: Option<u8>,
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn side(tag: &str, server: bool, script: &str) -> Side {
    let name = format!("abyssal-network-{tag}-{server}-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let autorun = folder.join("Mod/Lua/Autorun");
    std::fs::create_dir_all(&autorun).unwrap();
    std::fs::write(autorun.join("a.lua"), script).unwrap();
    let mods = vec![Mod {
        name: "Mod".to_owned(),
        root: folder.join("Mod"),
        workshop_id: None,
    }];
    let mut world = World::new();
    let settings = Settings {
        packages: mods.clone(),
        mods,
        data: folder.join("data"),
        server,
        multiplayer: true,
        ..Settings::default()
    };
    lua::start(&mut world, settings);
    let client = |id: u8, name: &str| ScriptClient {
        id,
        name: name.to_owned(),
        in_game: true,
        ..ScriptClient::default()
    };
    let clients = vec![
        ScriptClient {
            rights: permission::ALL,
            owner: true,
            ..client(1, "Ada")
        },
        ScriptClient {
            rights: permission::KICK,
            ..client(2, "Bo")
        },
    ];
    Side {
        world,
        folder,
        clients,
        me: (!server).then_some(2),
    }
}

impl Side {
    fn exchange(&mut self, messages: Vec<(Option<u8>, ScriptMessage)>) -> ScriptWishes {
        let news = ScriptNews {
            clients: self.clients.clone(),
            me: self.me,
            messages,
        };
        lua::exchange(&mut self.world, news)
    }

    fn lines(&mut self) -> Vec<String> {
        let lines = self.world.resource_mut::<Scripts>().take_lines();
        lines.into_iter().map(|l| l.text).collect()
    }
}

/// The bytes of a client's wishes.
fn bytes_of_client(names: &ClientNames, wishes: &ScriptWishes) -> Vec<Vec<u8>> {
    let mut all: Vec<_> = { wishes.listens.iter() }
        .filter_map(|n| names.listen(n))
        .collect();
    for post in &wishes.posts {
        let mut w = names.start(&post.name);
        w.write_bytes(&post.body);
        all.push(w.finish());
    }
    all
}

#[test]
fn a_question_and_its_answer() {
    let mut server = side(
        "answer",
        true,
        r#"
        Networking.Receive("config.request", function(message, sender)
            print(sender.Name, message.ReadBoolean(), message.ReadRangedInteger(-5, 100), message.ReadString())
            local answer = Networking.Start("config")
            answer.WriteString(json.serialize({ speed = 3 }))
            answer.WriteSingle(0.5)
            Networking.Send(answer, sender.Connection)
        end)
        "#,
    );
    let mut client = side(
        "answer",
        false,
        r#"
        Networking.Receive("config", function(message)
            print(json.parse(message.ReadString()).speed, message.ReadSingle())
        end)
        local message = Networking.Start("config.request")
        message.WriteBoolean(true)
        message.WriteRangedInteger(42, -5, 100)
        message.WriteString("Привет")
        Networking.Send(message)
        "#,
    );
    let (mut server_names, mut client_names) = (ServerNames::default(), ClientNames::default());
    // The server's script listens; the client then joins and asks for all numbers.
    for name in server.exchange(Vec::new()).listens {
        assert!(server_names.listen(&name).is_some());
    }
    let mut to_client = Vec::new();
    match server_names.read(ClientNames::sync(), "bo").unwrap() {
        Heard::Answer(bytes) => to_client.push(bytes),
        other => panic!("{other:?}"),
    }
    for bytes in to_client.drain(..) {
        client_names.read(bytes).unwrap();
    }
    let wishes = client.exchange(Vec::new());
    let mut for_server = Vec::new();
    for bytes in bytes_of_client(&client_names, &wishes) {
        match server_names.read(bytes, "bo").unwrap() {
            Heard::Message(message) => for_server.push((Some(2), message)),
            Heard::TellAll(bytes) => to_client.push(bytes),
            other => panic!("{other:?}"),
        }
    }
    let wishes = server.exchange(for_server);
    assert_eq!(server.lines(), ["Bo\ttrue\t42\tПривет"]);
    assert_eq!(wishes.posts.len(), 1);
    assert_eq!(wishes.posts[0].to, Some(2));
    let mut w = server_names.start(&wishes.posts[0].name);
    w.write_bytes(&wishes.posts[0].body);
    to_client.push(w.finish());
    let mut for_client = Vec::new();
    for bytes in to_client {
        let messages = client_names.read(bytes).unwrap();
        for_client.extend(messages.into_iter().map(|m| (None, m)));
    }
    client.exchange(for_client);
    assert_eq!(client.lines(), ["3\t0.5"]);
}

#[test]
fn who_is_there_and_what_they_may_do() {
    let script = r#"
        Hook.Add("think", "who", function()
            for client in Client.ClientList do
                print(client.Name, client.HasPermission(ClientPermissions.ManageSettings), client.HasPermission(ClientPermissions.Kick))
            end
            if CLIENT then
                print(Game.Client.MyClient.Name, Game.Client.IsServerOwner, Game.Client.HasPermission(ClientPermissions.All), Game.Server)
                Game.Client.SendConsoleCommand("help")
            else
                print(Game.Server.OwnerConnection == Client.ClientList[1].Connection, Game.Client)
            end
            Hook.Remove("think", "who")
        end)
    "#;
    let everybody = ["Ada\ttrue\ttrue", "Bo\tfalse\ttrue"];
    for (server, last) in [(true, "true\tnil"), (false, "Bo\tfalse\tfalse\tnil")] {
        let mut s = side("who", server, script);
        s.exchange(Vec::new());
        lua::update(&mut s.world, 0.1, false);
        assert_eq!(s.lines(), [everybody[0], everybody[1], last]);
        let commands = s.exchange(Vec::new()).commands;
        assert_eq!(commands.len(), usize::from(!server));
    }
}

#[test]
fn a_server_writes_into_the_chat() {
    let mut server = side(
        "chat",
        true,
        r#"
        Hook.Add("think", "chat", function()
            Game.SendMessage("for all", ChatMessageType.Server)
            local line = ChatMessage.Create("Doctor", "for one", ChatMessageType.Private, nil)
            line.Color = Color(1, 2, 3)
            Game.SendDirectChatMessage(line, Client.ClientList[2])
            Game.SendDirectChatMessage("", "a box", nil, 7, Client.ClientList[1])
            Client.ClientList[2].SetClientCharacter(nil)
            Hook.Remove("think", "chat")
        end)
        "#,
    );
    server.exchange(Vec::new());
    lua::update(&mut server.world, 0.1, false);
    let wishes = server.exchange(Vec::new());
    assert_eq!(server.lines(), [""; 0]);
    let said: Vec<_> = { wishes.lines.iter() }
        .map(|l| (l.sender.as_str(), l.text.as_str(), l.kind, l.to))
        .collect();
    assert_eq!(
        said,
        [
            ("", "for all", ChatMessageType::Server, None),
            ("Doctor", "for one", ChatMessageType::Private, Some(2)),
            ("", "a box", ChatMessageType::MessageBox, Some(1)),
        ]
    );
    assert_eq!(wishes.lines[1].color, Some([1, 2, 3, 255]));
    assert_eq!(wishes.control, [(2, None)]);
}

#[test]
fn a_message_has_one_direction() {
    let mut client = side(
        "direction",
        false,
        r#"
        local message = Networking.Start("a")
        print(pcall(function() return message.ReadByte() end))
        message.WriteByte(300)
        message.WriteColorR8G8B8(Color(1, 2, 3))
        print(message.LengthBytes)
        print(pcall(function() message.WriteRangedInteger(1, 5, 2) end))
        print(pcall(function() Networking.Start() end))
        "#,
    );
    let lines = client.lines();
    assert!(
        lines[0].starts_with("false") && lines[0].contains("to be sent"),
        "{lines:?}"
    );
    assert_eq!(lines[1], "4");
    assert!(
        lines[2].starts_with("false") && lines[3].starts_with("false"),
        "{lines:?}"
    );
}
