// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the server list shows: servers, filters, sorting and addresses.
//! Rules: `docs/specs/net-lobby-screen.md` §12, §13.

use std::cmp::Ordering;
use std::fmt;
use std::net::{IpAddr, Ipv6Addr};

use crate::screens::host_server::PlayStyle;
use crate::screens::net_lobby::ServerTags;

/// Port of an address without one.
pub const DEFAULT_PORT: u16 = 27015;

/// Longest server name and message (UTF-16 units), most players a real
/// server has (§12).
const MAX_NAME_LEN: usize = 60;
const MAX_MESSAGE_LEN: usize = 2000;
const MAX_PLAYERS: i32 = 1000;

/// The multiplayer modes that can be filtered.
pub(super) const MODES: [&str; 4] = ["sandbox", "mission", "pvp", "multiplayercampaign"];

/// Where a server is: host (IP address or name) and port, or the Steam account of the player who
/// hosts it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ServerAddress {
    /// IP address without brackets, or host name, or the account.
    pub host: String,
    /// Port; 0 for an account.
    pub port: u16,
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_account() {
            f.write_str(&self.host)
        } else if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// The account a text looks like (`net-steam.md` §8): `STEAM_1:0:7`, `STEAM64_…` or the bare number.
/// Whether there is such an account nobody asks here.
fn account(text: &str) -> Option<String> {
    let upper = text.to_ascii_uppercase();
    let digits = |t: &str| !t.is_empty() && t.len() <= 20 && t.chars().all(|c| c.is_ascii_digit());
    if let Some(rest) = upper.strip_prefix("STEAM_") {
        let parts: Vec<&str> = rest.split(':').collect();
        return (parts.len() == 3 && parts.iter().all(|p| digits(p))).then_some(upper);
    }
    // No port and no address is as long as the number of an account.
    let bare = upper.len() >= 16 && digits(&upper);
    let long = { upper.strip_prefix("STEAM64_") }.is_some_and(digits);
    (bare || long).then_some(upper)
}

impl ServerAddress {
    /// The server of a player, by their account.
    pub fn of_account(account: &str) -> Self {
        Self {
            host: account.to_owned(),
            port: 0,
        }
    }

    /// Whether it is a player's account and no address.
    pub fn is_account(&self) -> bool {
        self.port == 0
    }

    /// Reads what the player typed (§13); `None` when it cannot be an
    /// address. Host names are not looked up.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(account) = account(text) {
            return Some(Self::of_account(&account));
        }
        // A mistyped account is no host name.
        if text
            .get(..6)
            .is_some_and(|t| t.eq_ignore_ascii_case("STEAM_"))
        {
            return None;
        }
        let found = |host: &str, port: u16| {
            Some(Self {
                host: host.to_owned(),
                port,
            })
        };
        // Several colons: IPv6, in brackets when a port follows.
        if text.matches(':').count() > 1 || text.starts_with('[') {
            if let Ok(ip) = text.parse::<Ipv6Addr>() {
                return found(&ip.to_string(), DEFAULT_PORT);
            }
            let (host, rest) = text.strip_prefix('[')?.split_once(']')?;
            let ip: Ipv6Addr = host.parse().ok()?;
            let port = match rest.strip_prefix(':') {
                Some(port) => valid_port(port)?,
                None if rest.is_empty() => DEFAULT_PORT,
                None => return None,
            };
            return found(&ip.to_string(), port);
        }
        let (host, port) = match text.split_once(':') {
            Some((host, port)) => (host.trim(), valid_port(port)?),
            None => (text, DEFAULT_PORT),
        };
        if let Ok(ip) = host.parse::<IpAddr>() {
            return found(&ip.to_string(), port);
        }
        // Numbers and dots alone are a mistyped address, not a name.
        let numeric = host.chars().all(|c| c.is_ascii_digit() || c == '.');
        let labels = host.strip_suffix('.').unwrap_or(host).split('.');
        let plain = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
        let mut labels = labels.map(|l| !l.is_empty() && l.len() <= 63 && l.chars().all(plain));
        (!numeric && host.len() <= 253 && labels.all(|ok| ok))
            .then(|| found(host, port))
            .flatten()
    }
}

/// A port: what is no number counts as the default, as in the original; a
/// number no port can have is an error.
fn valid_port(text: &str) -> Option<u16> {
    match text.trim().parse::<i64>() {
        Ok(n) => u16::try_from(n).ok().filter(|n| *n > 0),
        Err(_) => Some(DEFAULT_PORT),
    }
}

/// How submarine and mode are chosen on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    /// By somebody.
    #[default]
    Manual,
    /// At random.
    Random,
    /// By vote.
    Vote,
}

impl SelectionMode {
    /// Text key.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Random => "Random",
            Self::Vote => "Vote",
        }
    }
}

/// A content package of a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerPackage {
    /// Name.
    pub name: String,
    /// The same package (by hash) is here.
    pub installed: bool,
}

/// A server of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerEntry {
    /// Where it is; no two servers of the list share it.
    pub address: ServerAddress,
    /// Name.
    pub name: String,
    /// Message.
    pub message: String,
    /// Game version (all 0 = unknown).
    pub version: [u32; 4],
    /// Connected players.
    pub players: i32,
    /// Most players.
    pub max_players: i32,
    /// A password is needed.
    pub has_password: bool,
    /// A round is running.
    pub game_started: bool,
    /// Play style.
    pub play_style: PlayStyle,
    /// Tags.
    pub tags: ServerTags,
    /// A DLC is enabled there.
    pub dlc: bool,
    /// Identifier of the game mode (empty = unknown).
    pub game_mode: String,
    /// Shown name of the server's language (empty = unknown).
    pub language: String,
    /// Name of the submarine (empty = unknown).
    pub submarine: String,
    /// How the submarine is chosen.
    pub sub_selection: SelectionMode,
    /// How the mode is chosen.
    pub mode_selection: SelectionMode,
    /// Spectating is allowed.
    pub allow_spectating: bool,
    /// Respawning is allowed.
    pub allow_respawn: bool,
    /// Content packages (none = unknown).
    pub packages: Vec<ServerPackage>,
    /// Ping in milliseconds.
    pub ping: Option<u32>,
    /// The server has answered; otherwise the entry shows what was known.
    pub answered: bool,
    /// Hosted by a player instead of a dedicated server.
    pub player_hosted: bool,
    /// A favourite.
    pub favorite: bool,
    /// Joined lately.
    pub recent: bool,
}

impl ServerEntry {
    /// A server of which only the address is known.
    pub fn new(address: ServerAddress, name: &str) -> Self {
        Self {
            address,
            name: name.to_owned(),
            message: String::new(),
            version: [0; 4],
            players: 0,
            max_players: 16,
            has_password: false,
            game_started: false,
            play_style: PlayStyle::Casual,
            tags: ServerTags::default(),
            dlc: false,
            game_mode: String::new(),
            language: String::new(),
            submarine: String::new(),
            sub_selection: SelectionMode::Manual,
            mode_selection: SelectionMode::Manual,
            allow_spectating: false,
            allow_respawn: false,
            packages: Vec::new(),
            ping: None,
            answered: false,
            player_hosted: false,
            favorite: false,
            recent: false,
        }
    }

    /// Can the game of version `ours` play there? The last number does not
    /// count.
    pub fn compatible(&self, ours: [u32; 4]) -> bool {
        self.version[..3] == ours[..3]
    }

    /// Not what a real server says of itself (§12): never listed.
    pub(super) fn is_broken(&self) -> bool {
        self.name.trim().is_empty()
            || self.name.encode_utf16().count() > MAX_NAME_LEN
            || self.name.contains(['\n', '\r'])
            || self.message.encode_utf16().count() > MAX_MESSAGE_LEN
            || self.players < 0
            || self.players > self.max_players.saturating_add(1)
            || !(1..=MAX_PLAYERS).contains(&self.max_players)
    }
}

/// Which servers are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerFilters {
    /// Only those of our version.
    pub same_version: bool,
    /// Only those without a password.
    pub no_password: bool,
    /// Not the full ones.
    pub hide_full: bool,
    /// Not the empty ones.
    pub hide_empty: bool,
    /// Play styles shown, in [`PlayStyle::ALL`] order.
    pub play_styles: [bool; 5],
    /// Modes shown: sandbox, mission, PvP, campaign.
    pub modes: [bool; 4],
}

impl Default for ServerFilters {
    fn default() -> Self {
        Self {
            same_version: true,
            no_password: false,
            hide_full: false,
            hide_empty: false,
            play_styles: [true; 5],
            modes: [true; 4],
        }
    }
}

impl ServerFilters {
    /// Is the server shown? `search`: lower case. A server that has not
    /// answered is not judged by what it would have said (Abyssal: the
    /// original hides favourites added by hand until they answer).
    pub(super) fn show(&self, s: &ServerEntry, search: &str, ours: [u32; 4]) -> bool {
        if !search.is_empty() && !s.name.to_lowercase().contains(search) {
            return false;
        }
        if !s.answered {
            return true;
        }
        let newer = s.version[..3] > ours[..3];
        let style = PlayStyle::ALL.iter().position(|p| *p == s.play_style);
        let mode = MODES
            .iter()
            .position(|m| m.eq_ignore_ascii_case(&s.game_mode));
        !(newer
            || (self.same_version && !s.compatible(ours))
            || (self.no_password && s.has_password)
            || (self.hide_full && s.players >= s.max_players)
            || (self.hide_empty && s.players <= 0)
            || style.is_some_and(|i| !self.play_styles[i])
            || mode.is_some_and(|i| !self.modes[i]))
    }
}

/// The columns of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Compatible,
    Password,
    Name,
    Started,
    Players,
    Ping,
}

impl Column {
    /// All, from left to right.
    pub const ALL: [Self; 6] = [
        Self::Compatible,
        Self::Password,
        Self::Name,
        Self::Started,
        Self::Players,
        Self::Ping,
    ];

    /// Width relative to the others.
    pub fn width(self) -> f32 {
        match self {
            Self::Compatible | Self::Password => 0.1,
            Self::Name => 0.7,
            Self::Started => 0.12,
            Self::Players | Self::Ping => 0.08,
        }
    }

    /// Text key.
    pub fn key(self) -> &'static str {
        match self {
            Self::Compatible => "ServerListCompatible",
            Self::Password => "ServerListHasPassword",
            Self::Name => "ServerListName",
            Self::Started => "ServerListRoundStarted",
            Self::Players => "ServerListPlayers",
            Self::Ping => "ServerListPing",
        }
    }

    /// Order of two servers (§12): those without a ping are always last.
    pub fn compare(
        self,
        a: &ServerEntry,
        b: &ServerEntry,
        ascending: bool,
        ours: [u32; 4],
    ) -> Ordering {
        let by_ping = b.ping.is_some().cmp(&a.ping.is_some());
        let order = match self {
            Self::Compatible => b.compatible(ours).cmp(&a.compatible(ours)),
            Self::Password => a.has_password.cmp(&b.has_password),
            Self::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            Self::Started => a.game_started.cmp(&b.game_started),
            Self::Players => b.players.cmp(&a.players),
            Self::Ping => b.ping.cmp(&a.ping),
        };
        by_ping.then(if ascending { order } else { order.reverse() })
    }
}

/// Everything the screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServerListData {
    /// The player's name.
    pub player_name: String,
    /// Our game version.
    pub version: [u32; 4],
    /// Every known server: favourites, recent ones and those found.
    pub servers: Vec<ServerEntry>,
    /// Filters to begin with.
    pub filters: ServerFilters,
    /// Servers are being asked.
    pub refreshing: bool,
    /// Why there are no servers of Steam's list, in words; empty: there are.
    pub notice: String,
    /// Steam is running: the servers of players can be joined by their account.
    pub steam: bool,
}

/// What the player did.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerListAction {
    /// Back to the main menu.
    Back,
    /// Ask the servers again.
    Refresh,
    /// Join this server; the player's name is set.
    Join {
        /// Where.
        address: ServerAddress,
        /// Its name (empty after a direct join).
        name: String,
    },
    /// Make a server a favourite, or not.
    Favorite {
        /// Where.
        address: ServerAddress,
        /// Its name.
        name: String,
        /// A favourite now.
        on: bool,
    },
    /// The player's name was changed.
    PlayerName(String),
    /// The filters were changed; keep them for the next time.
    Filters(ServerFilters),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Option<String> {
        ServerAddress::parse(text).map(|a| a.to_string())
    }

    #[test]
    fn addresses() {
        let ok = |text: &str, want: &str| assert_eq!(parse(text).as_deref(), Some(want), "{text}");
        ok("127.0.0.1", "127.0.0.1:27015");
        ok(" 10.0.0.7:27020 ", "10.0.0.7:27020");
        ok("localhost", "localhost:27015");
        ok("play.example.org:1234", "play.example.org:1234");
        ok("my_host-1", "my_host-1:27015");
        // As in the original, a port that is no number is ignored.
        ok("10.0.0.7:abc", "10.0.0.7:27015");
        ok("10.0.0.7:", "10.0.0.7:27015");
        ok("::1", "[::1]:27015");
        ok("[2001:db8::7]:99", "[2001:db8::7]:99");
        ok("[::1]", "[::1]:27015");
        // The servers of players.
        ok("steam_1:1:135", "STEAM_1:1:135");
        ok(" STEAM64_90071992547409920 ", "STEAM64_90071992547409920");
        ok("76561197960265999", "76561197960265999");
        assert!(ServerAddress::parse("STEAM_1:1:135").unwrap().is_account());
        assert!(!ServerAddress::parse("10.0.0.7").unwrap().is_account());
        for bad in [
            "STEAM_1:1",
            "STEAM_1:x:3",
            "",
            "   ",
            ":27015",
            "10.0.0",
            "10.0.0.256",
            "10.0.0.7:0",
            "10.0.0.7:70000",
            "a b",
            "host/path",
            "a..b",
            "1:2:3",
            "[::1",
            "[::1]x",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    fn server(name: &str) -> ServerEntry {
        ServerEntry {
            version: [1, 15, 40, 0],
            answered: true,
            ping: Some(50),
            ..ServerEntry::new(
                ServerAddress {
                    host: name.to_lowercase(),
                    port: 1,
                },
                name,
            )
        }
    }

    const OURS: [u32; 4] = [1, 15, 40, 0];

    #[test]
    fn broken_servers_are_not_listed() {
        assert!(!server("ok").is_broken());
        for name in [String::new(), "a\nb".into(), "x".repeat(61)] {
            assert!(
                ServerEntry {
                    name,
                    ..server("x")
                }
                .is_broken()
            );
        }
        let count = |players, max_players| {
            ServerEntry {
                players,
                max_players,
                ..server("x")
            }
            .is_broken()
        };
        assert!(!count(17, 16));
        assert!(count(18, 16) && count(-1, 16) && count(0, 0) && count(0, 1001));
    }

    #[test]
    fn filters() {
        let f = ServerFilters::default();
        let mut s = server("Alpha");
        assert!(f.show(&s, "", OURS) && f.show(&s, "lph", OURS));
        assert!(!f.show(&s, "beta", OURS));
        s.version = [1, 15, 40, 9];
        assert!(f.show(&s, "", OURS), "the last number does not count");
        s.version = [1, 14, 0, 0];
        assert!(!f.show(&s, "", OURS));
        let any = ServerFilters {
            same_version: false,
            ..f
        };
        assert!(any.show(&s, "", OURS));
        s.version = [1, 16, 0, 0];
        assert!(!any.show(&s, "", OURS), "newer ones are never shown");
        let s = ServerEntry {
            has_password: true,
            players: 16,
            game_mode: "PvP".into(),
            ..server("a")
        };
        let hides = |f: ServerFilters| !f.show(&s, "", OURS);
        assert!(!hides(f));
        assert!(hides(ServerFilters {
            no_password: true,
            ..f
        }));
        assert!(hides(ServerFilters {
            hide_full: true,
            ..f
        }));
        assert!(!hides(ServerFilters {
            hide_empty: true,
            ..f
        }));
        let modes = [true, true, false, true];
        assert!(hides(ServerFilters { modes, ..f }));
        let play_styles = [true, false, true, true, true];
        assert!(hides(ServerFilters { play_styles, ..f }));
        let silent = ServerEntry::new(s.address.clone(), "by hand");
        assert!(f.show(&silent, "", OURS));
    }

    #[test]
    fn sorting() {
        let mut list = [
            ServerEntry {
                ping: None,
                ..server("a")
            },
            ServerEntry {
                players: 3,
                ping: Some(10),
                ..server("C")
            },
            ServerEntry {
                has_password: true,
                ping: Some(90),
                ..server("b")
            },
        ];
        let mut order = |c: Column, ascending: bool| {
            list.sort_by(|a, b| c.compare(a, b, ascending, OURS));
            list.iter().map(|s| s.name.clone()).collect::<String>()
        };
        assert_eq!(order(Column::Name, true), "bCa");
        assert_eq!(order(Column::Name, false), "Cba");
        assert_eq!(order(Column::Players, true), "Cba");
        assert_eq!(order(Column::Ping, true), "bCa");
        assert_eq!(order(Column::Ping, false), "Cba");
        assert_eq!(order(Column::Password, true), "Cba");
    }
}
