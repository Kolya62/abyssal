// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console commands a server carries out for its clients and at its own console: their names, how
//! they are typed, and the reading of their arguments.
//!
//! Rules: `docs/specs/net-admin.md` §7.

/// A command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandInfo {
    /// Its names; the first one is the one that is shown and allowed.
    pub names: &'static [&'static str],
    /// How it is typed and what it does.
    pub help: &'static str,
}

const fn command(names: &'static [&'static str], help: &'static str) -> CommandInfo {
    CommandInfo { names, help }
}

/// All of them by name.
pub const LIST: [CommandInfo; 28] = [
    command(
        &["ban"],
        "ban <name> [duration] [reason]: throws a player out and keeps them out. A duration looks like 1d12h; without one the ban is for good.",
    ),
    command(
        &["banaddress", "banip"],
        "banaddress <address or account> [duration] [reason]: bans an address or an account.",
    ),
    command(
        &["banid"],
        "banid <number> [duration] [reason]: bans the player with this number in clientlist.",
    ),
    command(
        &["clientlist"],
        "clientlist: lists the players with their numbers and addresses.",
    ),
    command(
        &["givecommandperm"],
        "givecommandperm <player> <commands>: lets a player use console commands; all: every one.",
    ),
    command(
        &["giveperm"],
        "giveperm <player> <permission>: gives a player a permission.",
    ),
    command(
        &["giverank"],
        "giverank <player> <rank>: gives a player all permissions of a rank and no others.",
    ),
    command(&["kick"], "kick <name> [reason]: throws a player out."),
    command(
        &["kickid"],
        "kickid <number> [reason]: throws out the player with this number in clientlist.",
    ),
    command(
        &["msg"],
        "msg <text>: opens a box with a message on everybody's screen.",
    ),
    command(
        &["mute"],
        "mute <name>: nobody hears this player's voice any more.",
    ),
    command(
        &["resetkarma"],
        "resetkarma <player>: gives a player the best karma again.",
    ),
    command(
        &["revokecommandperm"],
        "revokecommandperm <player> <commands>: takes the permission for console commands back.",
    ),
    command(
        &["revokeperm"],
        "revokeperm <player> <permission>: takes a permission back.",
    ),
    command(
        &["say"],
        "say <text>: says something to everybody as the server.",
    ),
    command(
        &["servermsg"],
        "servermsg <text>: changes the message of the day.",
    ),
    command(
        &["servername"],
        "servername <name>: changes the name of the server.",
    ),
    command(
        &["setkarma"],
        "setkarma <player> <0-100>: sets the karma of a player.",
    ),
    command(
        &["setmaxplayers", "maxplayers"],
        "setmaxplayers <number>: changes how many players fit in.",
    ),
    command(
        &["setpassword", "setserverpassword", "password"],
        "setpassword [password]: changes the server's password; without one there is none.",
    ),
    command(
        &["showkarma"],
        "showkarma: lists the players and their karma.",
    ),
    command(
        &["showperm"],
        "showperm <player>: shows what a player may do.",
    ),
    command(&["togglekarma"], "togglekarma: switches karma on or off."),
    command(
        &["togglekarmatestmode", "karmatestmode"],
        "togglekarmatestmode: tells every player each change of their karma, and throws nobody out for it.",
    ),
    command(
        &["traitorlist"],
        "traitorlist: lists the traitors and their tasks.",
    ),
    command(
        &["triggertraitorevent", "starttraitoreventimmediately"],
        "triggertraitorevent [event]: gives somebody a traitor task now; without an event any that suits.",
    ),
    command(
        &["unban", "unbanaddress", "unbanip"],
        "unban <name or address>: lifts a ban.",
    ),
    command(&["unmute"], "unmute <name>: this player is heard again."),
];

/// The command with this name.
#[must_use]
pub fn find(name: &str) -> Option<&'static CommandInfo> {
    let mut all = LIST.iter();
    all.find(|c| c.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
}

/// Reads how long a ban lasts, in seconds: `1d 2.5h`, plain seconds, 0 for good (`Some(None)`).
/// `None` if it is no duration at all.
#[must_use]
pub fn duration(text: &str) -> Option<Option<f64>> {
    let text: String = text.split_whitespace().collect();
    let mut seconds = 0.0;
    let mut rest = text.replace(',', ".");
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
        let number: f64 = rest[..end.unwrap_or(rest.len())].parse().ok()?;
        let unit = end.and_then(|e| rest[e..].chars().next());
        let factor = match unit.map(|c| c.to_ascii_lowercase()) {
            Some('d') => 86_400.0,
            Some('h') => 3_600.0,
            Some('m') => 60.0,
            Some('s') => 1.0,
            // Seconds, if there is nothing before them.
            None if seconds == 0.0 => 1.0,
            _ => return None,
        };
        seconds += number * factor;
        rest = end.map_or_else(String::new, |e| rest[e + 1..].to_owned());
    }
    Some((seconds > 0.0).then_some(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_found_by_all_their_names() {
        assert!(LIST.is_sorted_by_key(|c| c.names[0]));
        assert!(LIST.iter().all(|c| c.help.starts_with(c.names[0])));
        assert_eq!(find("BanIP").map(|c| c.names[0]), Some("banaddress"));
        assert!(find("fly").is_none());
    }

    #[test]
    fn durations_have_units() {
        assert_eq!(duration("1d2h"), Some(Some(93_600.0)));
        assert_eq!(duration("1,5 H 30m"), Some(Some(7_200.0)));
        assert_eq!(duration("90"), Some(Some(90.0)));
        assert_eq!(duration("0"), Some(None));
        for none in ["", "being rude", "1x", "h", "1d5", "1..5h", "-3h", "2é"] {
            assert_eq!(duration(none), None, "{none}");
        }
    }
}
