// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Console commands a [`ServerSession`] carries out: for its clients, and at its own console.
//!
//! Rules: `docs/specs/net-admin.md` §7.

use abyssal_core::command_line::split_command;

use super::*;
use crate::rights::{FLAGS, Rights, flags_of, names_of};
use crate::server_commands::{CommandInfo, LIST, duration, find};
use crate::server_settings::MAX_PLAYERS;
use crate::who::{Account, Who};

/// The colour of answers that say no.
const RED: [u8; 4] = [255, 0, 0, 255];

/// Who types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// The client with this session number.
    Client(u8),
    /// Whoever sits at the server.
    Operator,
}

/// A line of the answer; `Err` if something is wrong.
type Line = Result<String, String>;

fn yes(text: impl Into<String>) -> Vec<Line> {
    vec![Ok(text.into())]
}

fn no(text: impl Into<String>) -> Vec<Line> {
    vec![Err(text.into())]
}

impl<S: Datagram> ServerSession<S> {
    /// Runs a line of client `k`, if it may, and answers.
    pub(super) fn console(&mut self, k: usize, line: &str) {
        let words = split_command(line);
        let Some(first) = words.first() else {
            return;
        };
        let client = &self.clients[k];
        let (id, name, owner) = (client.id, client.name.clone(), client.owner);
        // Passwords stay out of the log.
        let secret = find(first).filter(|c| c.names[0] == "setpassword");
        let shown = secret.map_or(line, |c| c.names[0]);
        let refuse = |s: &mut Self, why: &str| {
            let text = format!("{name} may not use \"{shown}\".");
            s.note(LogKind::ConsoleUsage, &text);
            s.answer(id, no(why));
        };
        if !owner && !client.may(permission::CONSOLE_COMMANDS) {
            return refuse(self, "You are not permitted to use console commands!");
        }
        let Some(command) = find(first) else {
            return self.answer(id, no(format!("Command \"{first}\" not found.")));
        };
        if !owner && !client.rights.may_run(command.names[0]) {
            let why = format!(
                "You are not permitted to use the command \"{}\"!",
                command.names[0]
            );
            return refuse(self, &why);
        }
        let text = format!("{name} uses \"{shown}\".");
        self.note(LogKind::ConsoleUsage, &text);
        let lines = self.run(By::Client(id), command, first, &words[1..]);
        self.answer(id, lines);
    }

    /// Runs a line typed at the server itself. Returns the answer.
    pub fn operator_line(&mut self, line: &str) -> Vec<String> {
        let words = split_command(line);
        let Some(first) = words.first() else {
            return Vec::new();
        };
        if first.eq_ignore_ascii_case("help") {
            return LIST.iter().map(|c| c.help.to_owned()).collect();
        }
        let lines = match find(first) {
            Some(command) => self.run(By::Operator, command, first, &words[1..]),
            None => no(format!("Command \"{first}\" not found.")),
        };
        { lines.into_iter() }
            .map(|l| l.unwrap_or_else(|e| e))
            .collect()
    }

    pub(super) fn answer(&mut self, to: u8, lines: Vec<Line>) {
        // The command may have thrown them out.
        let Some(k) = self.clients.iter().position(|c| c.id == to) else {
            return;
        };
        for line in lines {
            let color = line.is_err().then_some(RED);
            let text = line.unwrap_or_else(|e| e);
            let none = PlayerConnectionChangeType::None;
            let message = ServerChatMessage {
                custom_color: color,
                ..server_says(ChatMessageType::Console, &text, none)
            };
            self.queue(k, message);
        }
    }

    fn run(&mut self, by: By, command: &CommandInfo, typed: &str, args: &[String]) -> Vec<Line> {
        let name = command.names[0];
        if name == "clientlist" {
            return self.list_clients();
        }
        let one = args.first().map_or("", String::as_str);
        match name {
            "showkarma" => return self.list_karma(),
            "togglekarma" => {
                let on = !self.settings.on(Setting::KarmaEnabled);
                self.set_one(Setting::KarmaEnabled, Value::Bool(on));
                return yes(if on { "Karma is on." } else { "Karma is off." });
            }
            "togglekarmatestmode" => {
                return yes(if self.court.judge.toggle_test() {
                    "Players hear of every change of their karma."
                } else {
                    "Karma works as usual."
                });
            }
            "traitorlist" => return self.traitor_lines().into_iter().map(Ok).collect(),
            "triggertraitorevent" => {
                if !matches!(self.phase, Phase::Round(_)) {
                    return no("There is no round.");
                }
                self.traitors.wanted = Some(one.to_owned());
                return yes("A traitor is wanted.");
            }
            _ => {}
        }
        if name == "setpassword" {
            return self.password_by(by, args.first().map_or("", String::as_str));
        }
        let Some((whom, rest)) = args.split_first() else {
            return yes(command.help);
        };
        let text = args.join(" ");
        match name {
            "say" => {
                self.tell_all(ChatMessageType::Server, &text, None);
                Vec::new()
            }
            "msg" => {
                self.tell_all(ChatMessageType::MessageBox, &text, None);
                Vec::new()
            }
            "servername" | "servermsg" => {
                let setting = if name == "servername" {
                    Setting::ServerName
                } else {
                    Setting::ServerMessageText
                };
                self.set_one(setting, Value::Text(text));
                Vec::new()
            }
            "setmaxplayers" => match whom.parse::<i32>() {
                Ok(n) => {
                    self.set_one(Setting::MaxPlayers, Value::Int(n.clamp(1, MAX_PLAYERS)));
                    let n = self.settings.max_players();
                    yes(format!("The server takes {n} players now."))
                }
                Err(_) => no(format!("{whom} is not a valid player count.")),
            },
            "mute" | "unmute" => {
                let whom = args.join(" ");
                if self.set_muted(&whom, name == "mute") {
                    Vec::new()
                } else {
                    not_found(&whom)
                }
            }
            "kick" => match self.whole_name(args) {
                Some((k, rest)) => self.kick_by(by, k, &rest),
                None => not_found(&args.join(" ")),
            },
            "kickid" | "banid" => match whom.parse().ok().and_then(|id: u8| self.numbered(id)) {
                Some(k) if name == "kickid" => self.kick_by(by, k, &rest.join(" ")),
                Some(k) => self.ban_by(by, k, rest),
                None => no(format!("Client id \"{whom}\" not found.")),
            },
            "ban" => match self.named(whom) {
                Some(k) => self.ban_by(by, k, rest),
                None => {
                    let (seconds, reason) = ban_words(rest);
                    if self.ban_gone(whom, &reason, seconds) {
                        Vec::new()
                    } else {
                        not_found(whom)
                    }
                }
            },
            "banaddress" => self.ban_address(by, whom, rest),
            "unban" => {
                let whom = args.join(" ");
                let named = typed.eq_ignore_ascii_case(name) && self.lift_ban(&whom, true);
                if named || self.lift_ban(&whom, false) {
                    yes(format!("The ban of {whom} is lifted."))
                } else {
                    no(format!("\"{whom}\" is not banned."))
                }
            }
            "resetkarma" | "setkarma" => match self.meant(whom) {
                Some(k) => {
                    let typed = rest.first().map_or("", String::as_str);
                    let typed = if name == "resetkarma" { "100" } else { typed };
                    self.set_karma_of(k, typed)
                }
                None => not_found(whom),
            },
            _ => match self.meant(whom) {
                Some(k) => self.change(name, k, rest),
                None => not_found(whom),
            },
        }
    }

    // ---- whom ----

    fn named(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        { self.clients.iter() }.position(|c| c.name.to_lowercase() == name)
    }

    fn numbered(&self, id: u8) -> Option<usize> {
        self.clients.iter().position(|c| c.id == id)
    }

    /// A player by name, number or address.
    fn meant(&self, text: &str) -> Option<usize> {
        let number = || self.numbered(text.parse().ok()?);
        let address = || {
            let account = || Account::parse(text).map(Who::Account);
            let who = Who::parse_address(text).or_else(account)?;
            self.clients.iter().position(|c| c.who.is(&who))
        };
        self.named(text).or_else(number).or_else(address)
    }

    /// The player whose name the words begin with, and the rest of them: names with spaces are
    /// often typed without quotes.
    fn whole_name(&self, words: &[String]) -> Option<(usize, String)> {
        (1..=words.len()).rev().find_map(|n| {
            let k = self.named(&words[..n].join(" "))?;
            Some((k, words[n..].join(" ")))
        })
    }

    fn list_clients(&self) -> Vec<Line> {
        let row = |c: &Client| {
            Ok(format!(
                "- {}: {}, {}, ping {} ms",
                c.id, c.name, c.who.endpoint, c.ping
            ))
        };
        let frame = || Ok("***************".to_owned());
        let rows = self.clients.iter().map(row);
        [frame()].into_iter().chain(rows).chain([frame()]).collect()
    }

    // ---- karma ----

    fn list_karma(&self) -> Vec<Line> {
        let row = |c: &Client| {
            let karma = self.court.judge.karma(c.id);
            Ok(format!("- {}: {}, {karma}", c.id, c.name))
        };
        let frame = || Ok("***************".to_owned());
        let rows = self.clients.iter().map(row);
        [frame()].into_iter().chain(rows).chain([frame()]).collect()
    }

    fn set_karma_of(&mut self, k: usize, typed: &str) -> Vec<Line> {
        let karma = typed.parse::<f32>().ok();
        let Some(karma) = karma.filter(|v| (0.0..=100.0).contains(v)) else {
            return no(format!("\"{typed}\" is no karma: a number from 0 to 100."));
        };
        let (id, name) = (self.clients[k].id, self.clients[k].name.clone());
        self.court.judge.set(id, karma);
        yes(format!("The karma of {name} is {karma} now."))
    }

    // ---- out ----

    fn kick_by(&mut self, by: By, k: usize, reason: &str) -> Vec<Line> {
        if self.clients[k].owner {
            return no("The server's owner cannot be kicked.");
        }
        let reason = self.reason_of(by, "KickedBy", reason);
        self.throw_out(k, DisconnectReason::Kicked, &reason);
        Vec::new()
    }

    fn ban_by(&mut self, by: By, k: usize, words: &[String]) -> Vec<Line> {
        if self.clients[k].owner {
            return no("The server's owner cannot be banned.");
        }
        let (seconds, reason) = ban_words(words);
        let reason = self.reason_of(by, "BannedBy", &reason);
        self.ban(k, &reason, seconds);
        Vec::new()
    }

    fn ban_address(&mut self, by: By, text: &str, words: &[String]) -> Vec<Line> {
        let account = || Account::parse(text).map(Who::Account);
        let Some(who) = Who::parse_address(text).or_else(account) else {
            return no(format!("\"{text}\" is neither an address nor an account."));
        };
        let from = |c: &Client| !c.owner && c.who.is(&who);
        let ids: Vec<u8> = { self.clients.iter() }
            .filter(|c| from(c))
            .map(|c| c.id)
            .collect();
        let (seconds, reason) = ban_words(words);
        if ids.is_empty() {
            if !self.ban_who("Unnamed", who, &reason, seconds) {
                return no("The address of this machine cannot be banned.");
            }
            return yes(format!("{text} is banned."));
        }
        for id in ids {
            if let Some(k) = self.numbered(id) {
                self.ban_by(by, k, words);
            }
        }
        yes(format!("{text} is banned."))
    }

    fn reason_of(&self, by: By, key: &str, reason: &str) -> String {
        let name = match by {
            By::Client(id) => self.name_of(id),
            By::Operator => return reason.to_owned(),
        };
        door::or_by(reason, key, &name)
    }

    fn password_by(&mut self, by: By, password: &str) -> Vec<Line> {
        self.set_password(password);
        let key = if password.is_empty() {
            "PasswordRemovedByClient"
        } else {
            "PasswordChangedByClient"
        };
        if let By::Client(id) = by {
            let text = self
                .in_words(key)
                .replace("[clientname]", &self.name_of(id));
            self.tell_all(ChatMessageType::Server, &text, None);
            return Vec::new();
        }
        yes(if password.is_empty() {
            "The server has no password any more."
        } else {
            "The server has a new password."
        })
    }

    // ---- rights ----

    fn change(&mut self, command: &str, k: usize, args: &[String]) -> Vec<Line> {
        let name = self.clients[k].name.clone();
        let mut rights = self.clients[k].rights.clone();
        if command == "showperm" {
            return self.show(&name, &rights);
        }
        if self.clients[k].owner {
            return no(match command {
                "giverank" => "Cannot modify the rank of the server owner!",
                "givecommandperm" => "Cannot modify the command permissions of the server owner!",
                "revokecommandperm" => "Cannot revoke command permissions from the server owner!",
                "giveperm" => "The server owner has every permission.",
                _ => "Cannot revoke permissions from the server owner!",
            });
        }
        let what = args.join(" ");
        let mut out = Vec::new();
        match command {
            "giveperm" | "revokeperm" => {
                let Some(flags) = flags_of(&what).filter(|f| *f != 0) else {
                    let known: Vec<&str> = FLAGS.iter().map(|f| f.1).collect();
                    return vec![
                        Err(format!("\"{what}\" is not a valid permission!")),
                        Ok(format!("Valid permissions are: All, {}", known.join(", "))),
                    ];
                };
                let names = names_of(flags);
                out.push(Ok(if command == "giveperm" {
                    rights.flags |= flags;
                    format!("Granted {names} permissions to {name}.")
                } else {
                    rights.flags &= !flags;
                    format!("Revoked {names} permissions from {name}.")
                }));
            }
            "giverank" => {
                let Some(preset) = self.rights().1.find(&what) else {
                    let known: Vec<&str> =
                        self.rights().1.iter().map(|p| p.name.as_str()).collect();
                    return vec![
                        Err(format!("Rank \"{what}\" not found.")),
                        Ok(format!("Valid ranks are: {}", known.join(", "))),
                    ];
                };
                rights = preset.rights.clone();
                out.push(Ok(format!(
                    "Assigned the rank \"{}\" to {name}.",
                    preset.name
                )));
            }
            _ => {
                let gives = command == "givecommandperm";
                let named = self.commands_named(args, &mut out);
                if named.commands.is_empty() {
                    return out;
                }
                let list: Vec<&str> = named.commands.iter().map(String::as_str).collect();
                let list = list.join(", ");
                if gives {
                    rights.flags |= permission::CONSOLE_COMMANDS;
                    rights.commands.extend(named.commands);
                    out.push(Ok(format!(
                        "{name} may use the console commands {list} now."
                    )));
                } else {
                    rights.commands.retain(|c| !named.commands.contains(c));
                    if rights.commands.is_empty() {
                        rights.flags &= !permission::CONSOLE_COMMANDS;
                    }
                    let text = format!("{name} may not use the console commands {list} any more.");
                    out.push(Ok(text));
                }
            }
        }
        self.give_rights(k, rights);
        out
    }

    /// The commands meant by the words, by their first names; what is none is reported.
    fn commands_named(&self, words: &[String], out: &mut Vec<Line>) -> Rights {
        let presets = self.rights().1.iter();
        let foreign = presets.flat_map(|p| p.rights.commands.iter().map(String::as_str));
        let known: Vec<&str> = { LIST.iter().map(|c| c.names[0]) }.chain(foreign).collect();
        if words.first().is_some_and(|w| w.eq_ignore_ascii_case("all")) {
            return Rights::new(0, known);
        }
        let mut found = Vec::new();
        for word in words {
            let own = find(word).map(|c| c.names[0]);
            let other = || known.iter().find(|k| k.eq_ignore_ascii_case(word)).copied();
            match own.or_else(other) {
                Some(name) => found.push(name),
                None => out.push(Err(format!("Could not find the command \"{word}\"!"))),
            }
        }
        Rights::new(0, found)
    }

    fn show(&self, name: &str, rights: &Rights) -> Vec<Line> {
        if rights.flags == 0 {
            return yes(format!("{name} has no special permissions."));
        }
        let mut out = yes(format!("{name} has the following permissions:"));
        let has = FLAGS.iter().filter(|f| rights.may(f.0));
        out.extend(has.map(|f| Ok(format!("   - {}", f.1))));
        if rights.may(permission::CONSOLE_COMMANDS) {
            out.push(Ok(if rights.commands.is_empty() {
                "No permitted console commands.".to_owned()
            } else {
                "Permitted console commands:".to_owned()
            }));
            out.extend(rights.commands.iter().map(|c| Ok(format!("   - {c}"))));
        }
        out
    }
}

fn not_found(name: &str) -> Vec<Line> {
    no(format!("Client \"{name}\" not found."))
}

/// How long a ban lasts, if the first word says it, and why.
fn ban_words(words: &[String]) -> (Option<f64>, String) {
    match words
        .split_first()
        .and_then(|(first, rest)| Some((duration(first)?, rest)))
    {
        Some((seconds, rest)) => (seconds, rest.join(" ")),
        None => (None, words.join(" ")),
    }
}
