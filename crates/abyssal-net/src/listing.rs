// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server tells the list of servers about itself, and what the list makes of it.
//!
//! Rules: `docs/specs/net-steam.md` §9. The same values go into a lobby and to Steam's list of
//! dedicated servers, in two forms.

use std::collections::HashMap;

use crate::structs::ServerContentPackage;

/// The longest message of a dedicated server, in UTF-16 units.
const LONGEST_MESSAGE: usize = 2000;
/// The most bytes in one value of a dedicated server's message.
const MESSAGE_PART: usize = 127;
/// The most packages a dedicated server names.
const MOST_PACKAGES: usize = 10;
/// The longest name of a package that is read, in characters.
const LONGEST_PACKAGE: usize = 129;

/// A content package of a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedPackage {
    /// Its name.
    pub name: String,
    /// Its hash as text.
    pub hash: String,
    /// Its number in the Workshop with what stands before it; empty: none.
    pub id: String,
}

/// What is known of a server from the list.
#[derive(Debug, Clone, PartialEq, Default)]
#[allow(clippy::struct_excessive_bools)] // They are separate values of the list.
pub struct Listing {
    /// Its name.
    pub name: String,
    /// How many players fit in; 0: unknown.
    pub max_players: i32,
    /// It asks for a password.
    pub password: bool,
    /// Its welcome text.
    pub message: String,
    /// The version of the game.
    pub version: String,
    /// How many players are on it.
    pub players: i32,
    /// Its packages.
    pub packages: Vec<ListedPackage>,
    /// How many packages it has: there may be more than it names.
    pub package_count: usize,
    /// The names of those that are DLC.
    pub dlc: Vec<String>,
    /// How the mode is chosen.
    pub mode_selection: String,
    /// How the submarine is chosen.
    pub sub_selection: String,
    /// Players can talk.
    pub voice: bool,
    /// Players can watch.
    pub spectating: bool,
    /// Players come back during a round or between rounds.
    pub respawn: bool,
    /// How likely there is a traitor.
    pub traitors: f32,
    /// Players can hurt each other.
    pub friendly_fire: bool,
    /// It judges players by karma.
    pub karma: bool,
    /// A round is running.
    pub started: bool,
    /// The game mode.
    pub game_mode: String,
    /// The play style.
    pub play_style: String,
    /// The language.
    pub language: String,
    /// The submarine.
    pub submarine: String,
    /// Where it is on Steam's relay network.
    pub place: String,
}

/// Joins texts with commas; [`split`] undoes it.
#[must_use]
pub fn join<T: AsRef<str>>(texts: impl IntoIterator<Item = T>) -> String {
    let escaped = |t: T| t.as_ref().replace('\\', "\\\\").replace(',', "\\,");
    let all: Vec<String> = texts.into_iter().map(escaped).collect();
    all.join(",")
}

/// Takes apart what [`join`] has joined. `None`: it cannot be from there.
#[must_use]
pub fn split(text: &str) -> Option<Vec<String>> {
    let mut out = vec![String::new()];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ',' => out.push(String::new()),
            '\\' => {
                let c = chars.next().filter(|c| matches!(c, ',' | '\\'))?;
                out.last_mut()?.push(c);
            }
            c => out.last_mut()?.push(c),
        }
    }
    Some(out)
}

/// A truth value as .NET writes it.
fn truth(value: bool) -> String {
    if value { "True" } else { "False" }.to_owned()
}

/// The packages of a server as the list has them: those that matter for playing together.
#[must_use]
pub fn listed_packages(packages: &[ServerContentPackage]) -> (Vec<ListedPackage>, Vec<String>) {
    let matter = || packages.iter().filter(|p| p.is_mandatory);
    let listed = |p: &ServerContentPackage| ListedPackage {
        name: p.name.clone(),
        hash: p.hash_bytes.iter().map(|b| format!("{b:02X}")).collect(),
        id: p.ugc_id.clone(),
    };
    let dlc = |p: &&ServerContentPackage| !p.steam_app_id.is_empty();
    (
        matter().map(listed).collect(),
        matter().filter(dlc).map(|p| p.name.clone()).collect(),
    )
}

/// The parts of a message a dedicated server tells one by one, the last of them empty.
fn message_parts(message: &str) -> Vec<String> {
    let mut left = LONGEST_MESSAGE;
    let mut parts = vec![String::new()];
    for c in message.chars() {
        let Some(rest) = left.checked_sub(c.len_utf16()) else {
            break;
        };
        left = rest;
        let full = { parts.last() }.is_some_and(|p| p.len() + c.len_utf8() > MESSAGE_PART);
        if full {
            parts.push(String::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    if { parts.last() }.is_some_and(|p| !p.is_empty()) {
        parts.push(String::new());
    }
    parts
}

impl Listing {
    /// The values both kinds of server tell alike.
    fn common(&self) -> Vec<(String, String)> {
        let mut out: Vec<(&str, String)> = vec![
            ("version", self.version.clone()),
            ("playercount", self.players.to_string()),
            ("dlcpackages", join(&self.dlc)),
            ("modeselectionmode", self.mode_selection.clone()),
            ("subselectionmode", self.sub_selection.clone()),
            ("voicechatenabled", truth(self.voice)),
            ("allowspectating", truth(self.spectating)),
            ("allowrespawn", truth(self.respawn)),
            ("traitors", self.traitors.to_string()),
            ("friendlyfireenabled", truth(self.friendly_fire)),
            ("karmaenabled", truth(self.karma)),
            ("gamestarted", truth(self.started)),
            ("gamemode", self.game_mode.clone()),
            ("playstyle", self.play_style.clone()),
            ("language", self.language.clone()),
        ];
        if !self.submarine.is_empty() {
            out.push(("submarine", self.submarine.clone()));
        }
        if !self.place.is_empty() {
            out.push(("steampinglocation", self.place.clone()));
        }
        { out.into_iter() }
            .map(|(k, v)| (k.to_owned(), v))
            .collect()
    }

    /// The values of a lobby.
    #[must_use]
    pub fn lobby_values(&self) -> Vec<(String, String)> {
        let packages = |get: fn(&ListedPackage) -> &str| join(self.packages.iter().map(get));
        let own = [
            ("servername", self.name.clone()),
            ("maxplayers", self.max_players.to_string()),
            ("haspassword", truth(self.password)),
            ("message", self.message.clone()),
            ("contentpackage", packages(|p| &p.name)),
            ("contentpackagehash", packages(|p| &p.hash)),
            ("contentpackageid", packages(|p| &p.id)),
        ];
        let own = own.into_iter().map(|(k, v)| (k.to_owned(), v));
        own.chain(self.common()).collect()
    }

    /// The values of a dedicated server. Name, places and password are fields of Steam's own.
    #[must_use]
    pub fn server_values(&self) -> Vec<(String, String)> {
        let parts = message_parts(&self.message).into_iter().enumerate();
        let mut out: Vec<_> = parts
            .map(|(k, part)| (format!("message{k}"), part))
            .collect();
        let listed = self.packages.iter().take(MOST_PACKAGES).enumerate();
        out.extend(listed.map(|(k, p)| {
            let entry = join([&p.name, &p.hash, &p.id]);
            (format!("contentpackage{k}"), entry)
        }));
        out.push(("packagecount".to_owned(), self.package_count.to_string()));
        out.extend(self.common());
        out
    }

    /// Reads the values of a lobby or a dedicated server. What is missing or broken is as if it had
    /// not been told.
    #[must_use]
    pub fn read(values: &HashMap<String, String>) -> Self {
        let text = |key: &str| values.get(key).cloned().unwrap_or_default();
        let truth = |key: &str| text(key).trim().eq_ignore_ascii_case("true");
        let number = |key: &str| text(key).trim().parse::<i32>().ok();
        let packages = read_packages(values);
        let count = number("packagecount").and_then(|n| usize::try_from(n).ok());
        let traitors = text("traitors").trim().parse::<f32>().ok();
        let dlc = Some(text("dlcpackages")).filter(|t| !t.is_empty());
        let name = Some(text("servername")).filter(|n| !n.is_empty());
        Self {
            name: name.unwrap_or_else(|| text("name")),
            max_players: { number("maxplayers") }
                .or_else(|| number("maxplayernum"))
                .unwrap_or(0),
            password: truth("haspassword"),
            message: read_message(values),
            version: text("version"),
            players: number("playercount").unwrap_or(0),
            package_count: count.unwrap_or(packages.len()),
            packages,
            dlc: dlc.and_then(|t| split(&t)).unwrap_or_default(),
            mode_selection: text("modeselectionmode"),
            sub_selection: text("subselectionmode"),
            voice: truth("voicechatenabled"),
            spectating: truth("allowspectating"),
            respawn: truth("allowrespawn"),
            traitors: traitors.filter(|t| t.is_finite()).unwrap_or(0.0),
            friendly_fire: truth("friendlyfireenabled"),
            karma: truth("karmaenabled"),
            started: truth("gamestarted"),
            game_mode: text("gamemode"),
            play_style: text("playstyle"),
            language: text("language"),
            submarine: text("submarine"),
            place: text("steampinglocation"),
        }
    }

    /// Whether anything in it is no DLC and not the game itself.
    #[must_use]
    pub fn is_modded(&self, vanilla: &str) -> bool {
        let known =
            |p: &ListedPackage| p.name.eq_ignore_ascii_case(vanilla) || self.dlc.contains(&p.name);
        self.package_count > self.packages.len() || !self.packages.iter().all(known)
    }
}

/// The values `<name>0`, `<name>1` and so on up to the first empty one.
fn numbered<'a>(values: &'a HashMap<String, String>, name: &str) -> Vec<&'a str> {
    let value = |k: usize| values.get(&format!("{name}{k}")).map(String::as_str);
    { 0.. }
        .map_while(|k| value(k).filter(|v| !v.is_empty()))
        .collect()
}

fn read_message(values: &HashMap<String, String>) -> String {
    let whole = values.get("message").filter(|m| !m.is_empty());
    whole.map_or_else(|| numbered(values, "message").concat(), Clone::clone)
}

fn read_packages(values: &HashMap<String, String>) -> Vec<ListedPackage> {
    let single = numbered(values, "contentpackage");
    if !single.is_empty() {
        let read = |entry: &str| {
            let [name, hash, id] = split(entry)?.try_into().ok()?;
            Some(ListedPackage { name, hash, id })
        };
        // One that cannot be read makes them all unknown.
        let all: Option<Vec<_>> = single.into_iter().map(read).collect();
        return all.unwrap_or_default();
    }
    let list = |key: &str| match values.get(key).filter(|t| !t.is_empty()) {
        Some(text) => split(text).unwrap_or_default(),
        None => Vec::new(),
    };
    let (names, hashes) = (list("contentpackage"), list("contentpackagehash"));
    let mut ids = list("contentpackageid");
    if ids.is_empty() {
        ids.push(String::new());
    }
    if names.len() != hashes.len() || names.len() != ids.len() {
        return Vec::new();
    }
    let all = names.into_iter().zip(hashes).zip(ids);
    all.map(|((name, hash), id)| ListedPackage {
        name: name.chars().take(LONGEST_PACKAGE).collect(),
        hash,
        id,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> Listing {
        let package = |name: &str, id: &str| ListedPackage {
            name: name.to_owned(),
            hash: "0AFF".to_owned(),
            id: id.to_owned(),
        };
        Listing {
            name: "Tief, tiefer".to_owned(),
            max_players: 12,
            password: true,
            message: "Hallo\nKapitän".to_owned(),
            version: "1.15.41.0".to_owned(),
            players: 3,
            packages: vec![
                package("Vanilla", ""),
                package("A, \\B", "STEAM_WORKSHOP_1"),
            ],
            package_count: 2,
            dlc: vec!["Home, Harbor".to_owned()],
            mode_selection: "Vote".to_owned(),
            sub_selection: "Manual".to_owned(),
            voice: true,
            spectating: false,
            respawn: true,
            traitors: 0.5,
            friendly_fire: true,
            karma: false,
            started: true,
            game_mode: "mission".to_owned(),
            play_style: "SomethingDifferent".to_owned(),
            language: "German".to_owned(),
            submarine: "Azimuth".to_owned(),
            place: "fra=1".to_owned(),
        }
    }

    fn map(values: Vec<(String, String)>) -> HashMap<String, String> {
        values.into_iter().collect()
    }

    #[test]
    fn a_lobby_is_read_as_it_was_told() {
        let told = listing();
        let values = map(told.lobby_values());
        assert_eq!(values["haspassword"], "True");
        assert_eq!(values["contentpackage"], "Vanilla,A\\, \\\\B");
        assert_eq!(values["contentpackageid"], ",STEAM_WORKSHOP_1");
        assert_eq!(values["traitors"], "0.5");
        assert_eq!(Listing::read(&values), told);
    }

    #[test]
    fn a_dedicated_server_is_read_as_it_was_told() {
        let mut told = listing();
        told.message = "Привет, ".repeat(60);
        told.packages = vec![told.packages[1].clone(); 12];
        told.package_count = 12;
        let values = map(told.server_values());
        assert!(values.values().all(|v| v.len() <= 127));
        assert!(!values.contains_key("servername") && !values.contains_key("contentpackage10"));
        let read = Listing::read(&values);
        assert_eq!(read.message, told.message);
        assert_eq!((read.packages.len(), read.package_count), (10, 12));
        assert_eq!(read.packages[0], told.packages[0]);
        assert_eq!((read.max_players, read.password), (0, false));
    }

    #[test]
    fn a_shorter_message_ends_before_the_old_one() {
        assert_eq!(message_parts(""), [""]);
        let parts = message_parts(&"a".repeat(127));
        assert_eq!((parts.len(), parts[1].as_str()), (2, ""));
        assert_eq!(message_parts(&"a".repeat(128)).len(), 3);
        let long = message_parts(&"ж".repeat(3000));
        assert_eq!(long.concat().chars().count(), 2000);
        // 63 characters of two bytes each fit into 127.
        assert_eq!(long[0].len(), 126);
        // No half of a pair at the end.
        let pairs = message_parts(&format!("a{}", "😀".repeat(1500)));
        assert_eq!(pairs.concat().encode_utf16().count(), 1999);
    }

    #[test]
    fn lists_that_cannot_be_lists_are_none() {
        assert_eq!(split("a\\,b,c\\\\"), Some(vec!["a,b".into(), "c\\".into()]));
        assert_eq!(split(""), Some(vec![String::new()]));
        for broken in ["\\", "a\\b", "a,b\\"] {
            assert_eq!(split(broken), None, "{broken}");
        }
        let texts = ["", ",", "\\,", "x"];
        assert_eq!(split(&join(texts)).unwrap(), texts);

        let read = |pairs: &[(&str, &str)]| {
            let pairs = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
            Listing::read(&pairs.collect())
        };
        let unequal = [("contentpackage", "a,b"), ("contentpackagehash", "1")];
        assert!(read(&unequal).packages.is_empty());
        let one = [("contentpackage", "a"), ("contentpackagehash", "1")];
        assert_eq!(read(&one).packages.len(), 1);
        let broken = [("contentpackage0", "a,1,"), ("contentpackage1", "b,2")];
        assert!(read(&broken).packages.is_empty());
        let old = read(&[("name", "Old"), ("maxplayernum", "9"), ("traitors", "NaN")]);
        assert_eq!(
            (old.name.as_str(), old.max_players, old.traitors),
            ("Old", 9, 0.0)
        );
    }

    #[test]
    fn dlc_is_no_mod() {
        let mut l = listing();
        assert!(l.is_modded("Vanilla"));
        l.packages[1].name = "Home, Harbor".to_owned();
        assert!(!l.is_modded("Vanilla"));
        l.package_count = 5;
        assert!(l.is_modded("Vanilla"));
    }
}
