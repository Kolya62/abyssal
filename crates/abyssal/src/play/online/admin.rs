// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who may do what on a server, as the lobby screen shows it, and what is typed into the console.
//!
//! Rules: `docs/specs/net-admin.md` §1, §4, §7.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use abyssal_core::command_line::split_command;
use abyssal_net::client_session::{Lobby, ServerCommand, permission};
use abyssal_net::rights::{FLAGS, Presets, Rights};
use abyssal_net::server_commands::{self, duration};
use abyssal_ui::screens::net_lobby as ui;

/// The rights there are: the presets of this machine, and all console commands it has heard of.
#[must_use]
pub fn rights_view(presets: &Presets) -> Arc<ui::RightsView> {
    let foreign = presets.iter().flat_map(|p| p.rights.commands.iter());
    let mut commands: BTreeMap<String, Option<String>> =
        foreign.map(|c| (c.clone(), None)).collect();
    for c in server_commands::LIST {
        commands.insert(c.names[0].to_owned(), Some(c.help.to_owned()));
    }
    Arc::new(ui::RightsView {
        flags: FLAGS.iter().map(|f| (f.0, f.1.to_owned())).collect(),
        ranks: { presets.iter() }
            .map(|p| ui::RankView {
                name: p.name.clone(),
                description: p.description.clone(),
                flags: p.rights.flags,
                commands: p.rights.commands.iter().cloned().collect(),
            })
            .collect(),
        commands: commands.into_iter().collect(),
    })
}

/// What a client may do: the flags, and the commands in order.
#[must_use]
pub fn rights_of(lobby: &Lobby, client: u8) -> (u32, Vec<String>) {
    let Some(p) = lobby.permissions.get(&client) else {
        return (0, Vec::new());
    };
    let commands: BTreeSet<String> = Rights::new(p.permissions, &p.console_commands).commands;
    (p.permissions, commands.into_iter().collect())
}

/// Whether somebody with these flags can be kicked and banned.
#[must_use]
pub fn can_be_kicked(owner: bool, flags: u32) -> bool {
    let staff = permission::KICK | permission::BAN | permission::UNBAN;
    !owner && flags & staff == 0
}

/// What the server is asked for a line of the console. Kicks and bans need their own rights, not
/// that for the command.
#[must_use]
pub fn request_of(line: &str, cursor: [f32; 2], lobby: &Lobby) -> ServerCommand {
    let as_typed = || ServerCommand::Console {
        line: line.to_owned(),
        cursor,
    };
    let words = split_command(line);
    let [command, whom, rest @ ..] = &words[..] else {
        return as_typed();
    };
    let command = command.to_lowercase();
    let numbered = || {
        let id: u8 = whom.parse().ok()?;
        let client = lobby.clients.iter().find(|c| c.session_id == id);
        client.map(|c| c.name.clone())
    };
    let name = match command.as_str() {
        "kick" | "ban" | "unban" => Some(whom.clone()),
        "kickid" | "banid" => numbered(),
        _ => None,
    };
    let Some(name) = name else {
        return as_typed();
    };
    match command.as_str() {
        "unban" => ServerCommand::Unban {
            who: words[1..].join(" "),
            by_name: true,
        },
        "kick" | "kickid" => ServerCommand::Kick {
            name,
            reason: rest.join(" "),
        },
        _ => {
            let lasts = rest.first().and_then(|w| duration(w));
            let reason = if lasts.is_some() { &rest[1..] } else { rest };
            ServerCommand::Ban {
                name,
                reason: reason.join(" "),
                seconds: lasts.flatten().unwrap_or(0.0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kicks_and_bans_are_requests_of_their_own() {
        let lobby = Lobby::default();
        let of = |line: &str| request_of(line, [1.0, 2.0], &lobby);
        let kick = ServerCommand::Kick {
            name: "Ann B".into(),
            reason: "too loud".into(),
        };
        assert_eq!(of("kick \"Ann B\" too loud"), kick);
        let ban = |reason: &str, seconds: f64| ServerCommand::Ban {
            name: "Ann".into(),
            reason: reason.into(),
            seconds,
        };
        assert_eq!(of("BAN Ann 2h too loud"), ban("too loud", 7200.0));
        assert_eq!(of("ban Ann too loud"), ban("too loud", 0.0));
        for line in ["kickid 9", "clientlist", "kick", "say \"a b\""] {
            let console = ServerCommand::Console {
                line: line.into(),
                cursor: [1.0, 2.0],
            };
            assert_eq!(of(line), console, "the server answers");
        }
    }
}
