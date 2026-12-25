// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings of a server: their names and defaults, the `serversettings.xml` file and the block
//! that carries them to the clients.
//!
//! Rules: `docs/specs/net-lobby.md` §3, §4.
//!
//! The original's file is read as the starting point; Abyssal's own copy is written elsewhere
//! (ADR 0032). Attributes this list does not know are kept as they are.

use std::path::Path;

use abyssal_config::CampaignSettings;
use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_xml::format::{bool_s, float_s};
use abyssal_xml::lossless::{RawDocument, RawElement};

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::event_queue::EventTimes;

/// What a setting's value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Yes or no.
    Bool,
    /// A whole number.
    Int,
    /// A number.
    Float,
    /// Text: a name, an identifier or the name of an option.
    Text,
}

/// Who gets to know a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Sent to the clients.
    Server,
    /// Not sent.
    Local,
    /// Sent, but part of the karma rules, which have a file of their own.
    Karma,
}

struct Def {
    name: &'static str,
    kind: Kind,
    default: &'static str,
    scope: Scope,
}

macro_rules! settings {
    ($($name:ident: $kind:ident = $default:literal, $scope:ident;)+) => {
        /// A server setting, named as in the file.
        #[allow(missing_docs)] // The names are the file's.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Setting { $($name),+ }

        impl Setting {
            /// Every setting, in the order of the file.
            pub const ALL: &'static [Setting] = &[$(Setting::$name),+];

            fn def(self) -> &'static Def {
                const DEFS: &[Def] = &[$(Def {
                    name: stringify!($name),
                    kind: Kind::$kind,
                    default: $default,
                    scope: Scope::$scope,
                }),+];
                &DEFS[self as usize]
            }
        }
    };
}

settings! {
    ServerName: Text = "", Server;
    ServerMessageText: Text = "", Server;
    IsPublic: Bool = "True", Server;
    TickRate: Int = "20", Server;
    MaxLagCompensation: Int = "150", Server;
    RequireAuthentication: Bool = "True", Server;
    RandomizeSeed: Bool = "True", Server;
    UseRespawnShuttle: Bool = "True", Server;
    RespawnInterval: Float = "30", Server;
    MaxTransportTime: Float = "180", Server;
    MinRespawnRatio: Float = "0.2", Server;
    SkillLossPercentageOnDeath: Float = "20", Server;
    SkillLossPercentageOnImmediateRespawn: Float = "10", Server;
    ReplaceCostPercentage: Float = "100", Server;
    AllowBotTakeoverOnPermadeath: Bool = "True", Server;
    IronmanMode: Bool = "False", Server;
    AutoRestartInterval: Float = "60", Server;
    StartWhenClientsReady: Bool = "False", Server;
    PvpTeamSelectionMode: Text = "PlayerPreference", Server;
    PvpAutoBalanceThreshold: Int = "1", Server;
    StartWhenClientsReadyRatio: Float = "0.8", Server;
    PvPStunResist: Float = "0", Server;
    PvPSpawnMonsters: Bool = "False", Server;
    PvPSpawnWrecks: Bool = "True", Server;
    Biome: Text = "Random", Server;
    SelectedOutpostName: Text = "Random", Server;
    AllowSpectating: Bool = "True", Server;
    AllowAFK: Bool = "True", Server;
    SaveServerLogs: Bool = "True", Server;
    AllowModDownloads: Bool = "True", Server;
    AllowFileTransfers: Bool = "True", Server;
    AllowRemoteCampaignInteractions: Bool = "False", Server;
    VoiceChatEnabled: Bool = "True", Server;
    PlayStyle: Text = "Casual", Server;
    LosMode: Text = "Transparent", Server;
    ShowEnemyHealthBars: Text = "ShowAll", Server;
    LinesPerLogFile: Int = "800", Server;
    AutoRestart: Bool = "False", Server;
    AllowVoteKick: Bool = "True", Server;
    AllowEndVoting: Bool = "True", Server;
    RespawnMode: Text = "MidRound", Server;
    BotCount: Int = "0", Server;
    MaxBotCount: Int = "16", Server;
    BotSpawnMode: Text = "Normal", Server;
    DisableBotConversations: Bool = "False", Server;
    SelectedLevelDifficulty: Float = "0", Server;
    AllowDisguises: Bool = "True", Server;
    AllowRewiring: Bool = "True", Server;
    AllowImmediateItemDelivery: Bool = "True", Server;
    LockAllDefaultWires: Bool = "False", Server;
    AllowLinkingWifiToChat: Bool = "False", Server;
    AllowFriendlyFire: Bool = "True", Server;
    AllowDragAndDropGive: Bool = "True", Server;
    DestructibleOutposts: Bool = "True", Server;
    KillableNPCs: Bool = "True", Server;
    BanAfterWrongPassword: Bool = "True", Server;
    MaxPasswordRetriesBeforeBan: Int = "3", Server;
    EnableDoSProtection: Bool = "True", Server;
    MaxPacketAmount: Int = "4000", Server;
    SelectedSubmarine: Text = "", Server;
    SelectedShuttle: Text = "", Server;
    TraitorProbability: Float = "0", Server;
    TraitorDangerLevel: Int = "1", Server;
    TraitorsMinPlayerCount: Int = "1", Server;
    MinPercentageOfPlayersForTraitorAccusation: Float = "50", Server;
    Language: Text = "", Server;
    SubSelectionMode: Text = "Manual", Server;
    ModeSelectionMode: Text = "Manual", Server;
    EndVoteRequiredRatio: Float = "0.6", Server;
    VoteRequiredRatio: Float = "0.6", Server;
    VoteTimeout: Float = "30", Server;
    KickVoteRequiredRatio: Float = "0.6", Server;
    DisallowKickVoteTime: Float = "120", Server;
    KillDisconnectedTime: Float = "300", Server;
    DespawnDisconnectedPermadeathTime: Float = "10", Server;
    KickAFKTime: Float = "600", Server;
    MinimumMidRoundSyncTimeout: Float = "30", Server;
    RoundStartSyncDuration: Float = "120", Server;
    EventRemovalTime: Float = "15", Server;
    OldReceivedEventKickTime: Float = "20", Server;
    OldEventKickTime: Float = "40", Server;
    TimeoutThresholdNotInGame: Float = "60", Server;
    TimeoutThresholdInGame: Float = "10", Server;
    KarmaEnabled: Bool = "False", Server;
    KarmaPreset: Text = "default", Server;
    GameModeIdentifier: Text = "sandbox", Server;
    MissionTypes: Text = "All", Server;
    MaxPlayers: Int = "8", Server;
    AutoBanTime: Float = "3600", Server;
    MaxAutoBanTime: Float = "86400", Server;
    LootedMoneyDestination: Text = "Bank", Server;
    MaximumMoneyTransferRequest: Int = "999999", Server;
    NewCampaignDefaultSalary: Float = "0", Server;
    TrackOpponentInPvP: Bool = "True", Server;
    DisembarkPointAllowance: Int = "7", Server;
    SelectedCoalitionPerks: Text = "", Local;
    WinScorePvP: Int = "200", Server;
    SelectedSeparatistsPerks: Text = "", Local;
    ResetKarmaBetweenRounds: Bool = "True", Karma;
    KarmaDecay: Float = "0.1", Karma;
    KarmaDecayThreshold: Float = "50", Karma;
    KarmaIncrease: Float = "0.15", Karma;
    KarmaIncreaseThreshold: Float = "50", Karma;
    StructureRepairKarmaIncrease: Float = "0.05", Karma;
    StructureDamageKarmaDecrease: Float = "0.1", Karma;
    MaxStructureDamageKarmaDecreasePerSecond: Float = "15", Karma;
    ItemRepairKarmaIncrease: Float = "0.03", Karma;
    ReactorOverheatKarmaDecrease: Float = "0.5", Karma;
    ReactorMeltdownKarmaDecrease: Float = "30", Karma;
    DamageEnemyKarmaIncrease: Float = "0.1", Karma;
    HealFriendlyKarmaIncrease: Float = "0.2", Karma;
    DamageFriendlyKarmaDecrease: Float = "0.25", Karma;
    StunFriendlyKarmaDecrease: Float = "0.25", Karma;
    StunFriendlyKarmaDecreaseThreshold: Float = "0.3", Karma;
    ExtinguishFireKarmaIncrease: Float = "1", Karma;
    DangerousItemStealKarmaDecrease: Float = "15", Karma;
    DangerousItemStealBots: Bool = "False", Karma;
    BallastFloraKarmaIncrease: Float = "0.05", Karma;
    AllowedWireDisconnectionsPerMinute: Int = "5", Karma;
    WireDisconnectionKarmaDecrease: Float = "6", Karma;
    SteerSubKarmaIncrease: Float = "0.15", Karma;
    SpamFilterKarmaDecrease: Float = "15", Karma;
    HerpesThreshold: Float = "40", Karma;
    KickBanThreshold: Float = "1", Karma;
    KicksBeforeBan: Int = "0", Karma;
    KarmaNotificationInterval: Float = "10", Karma;
    AllowedRetaliationTime: Float = "120", Karma;
    DangerousItemContainKarmaDecrease: Float = "5", Karma;
    IsDangerousItemContainKarmaDecreaseIncremental: Bool = "True", Karma;
    MaxDangerousItemContainKarmaDecrease: Float = "30", Karma;
}

impl Setting {
    /// The name in the file.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.def().name
    }

    /// What its value is.
    #[must_use]
    pub fn kind(self) -> Kind {
        self.def().kind
    }

    /// The setting with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        { Self::ALL.iter().copied() }.find(|s| s.name().eq_ignore_ascii_case(name))
    }

    /// The rules of karma.
    pub fn karma() -> impl Iterator<Item = Self> {
        { Self::ALL.iter().copied() }.filter(|s| s.def().scope == Scope::Karma)
    }

    /// The setting's number on the wire. 0 ends the list there, so no setting has it.
    fn key(self) -> u32 {
        identifier_hash(self.name()).max(1)
    }

    fn of_key(key: u32) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|s| s.def().scope != Scope::Local && s.key() == key)
    }
}

/// A setting's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Yes or no.
    Bool(bool),
    /// A whole number.
    Int(i32),
    /// A number.
    Float(f32),
    /// Text.
    Text(String),
}

impl Value {
    /// Reads a value from a file; `None` if it is none of this kind.
    #[must_use]
    pub fn parse(kind: Kind, text: &str) -> Option<Self> {
        let trimmed = text.trim();
        Some(match kind {
            Kind::Bool => Self::Bool(abyssal_xml::values::parse_bool(trimmed).ok()?),
            Kind::Int => Self::Int(trimmed.parse().ok()?),
            Kind::Float => Self::Float(abyssal_xml::format::parse_float_any(trimmed)?),
            Kind::Text => Self::Text(text.to_owned()),
        })
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(v) => f.write_str(bool_s(*v)),
            Self::Int(v) => write!(f, "{v}"),
            Self::Float(v) => f.write_str(&float_s(*v)),
            Self::Text(v) => f.write_str(v),
        }
    }
}

/// The play styles, in the order of their numbers.
const PLAY_STYLES: [&str; 5] = [
    "Serious",
    "Casual",
    "Roleplay",
    "Rampage",
    "SomethingDifferent",
];

/// The settings of a server.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerSettings {
    values: Vec<Value>,
    /// The port players connect to.
    pub port: u16,
    /// The port Steam asks a dedicated server for its values at.
    pub query_port: u16,
    /// The password; empty: none.
    pub password: String,
    /// Submarines nobody can choose, by name.
    pub hidden_subs: Vec<String>,
    /// Species that do not appear.
    pub disabled_monsters: Vec<String>,
    /// Items delivered at the start of every round, with their amounts.
    pub extra_cargo: Vec<(String, u8)>,
    /// The disembark perks of the coalition and of the separatists, by identifier.
    pub perks: [Vec<String>; 2],
    /// The file as read; everything unknown in it survives saving.
    file: RawElement,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            values: Setting::ALL
                .iter()
                .map(|s| {
                    let def = s.def();
                    Value::parse(def.kind, def.default).unwrap_or(Value::Text(String::new()))
                })
                .collect(),
            port: 27015,
            query_port: 27016,
            password: String::new(),
            hidden_subs: Vec::new(),
            disabled_monsters: Vec::new(),
            extra_cargo: Vec::new(),
            perks: Default::default(),
            file: RawElement::new("serversettings"),
        }
    }
}

/// The attributes with the perks of the teams.
const PERKS: [&str; 2] = ["SelectedCoalitionPerks", "SelectedSeparatistsPerks"];

fn split(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl ServerSettings {
    /// Reads a settings file's text. Values that cannot be read keep their defaults.
    pub fn parse(bytes: &[u8]) -> Result<Self, abyssal_xml::XmlError> {
        let file = RawDocument::parse_bytes(bytes)?.root;
        let mut settings = Self::default();
        for &setting in Setting::ALL {
            let Some(text) = file.attr(setting.name()) else {
                continue;
            };
            match Value::parse(setting.kind(), text) {
                Some(v) => settings.values[setting as usize] = v,
                None => tracing::warn!("server settings: {}={text:?}", setting.name()),
            }
        }
        if let Some(port) = file.attr("port").and_then(|v| v.trim().parse().ok()) {
            settings.port = port;
        }
        if let Some(port) = file.attr("queryport").and_then(|v| v.trim().parse().ok()) {
            settings.query_port = port;
        }
        settings.password = file.attr("password").unwrap_or_default().to_owned();
        settings.hidden_subs = split(file.attr("HiddenSubs").unwrap_or_default());
        settings.disabled_monsters = split(file.attr("DisabledMonsters").unwrap_or_default());
        // These lists have semicolons.
        let perks = |name| file.attr(name).unwrap_or_default().replace(';', ",");
        settings.perks = PERKS.map(|name| split(&perks(name)));
        settings.file = file;
        Ok(settings)
    }

    /// Reads Abyssal's own file, or the original's if there is none yet, or takes the defaults.
    #[must_use]
    pub fn load(own: &Path, original: Option<&Path>) -> Self {
        for path in std::iter::once(own).chain(original) {
            match std::fs::read(path) {
                Ok(bytes) => match Self::parse(&bytes) {
                    Ok(settings) => return settings,
                    Err(e) => tracing::error!("{}: {e}", path.display()),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::error!("{}: {e}", path.display()),
            }
        }
        Self::default()
    }

    /// Remembers the settings of the last campaign that was begun here.
    pub fn remember_campaign(&mut self, settings: &CampaignSettings) {
        let mut element = RawElement::new("campaignsettings");
        for (key, text) in settings.to_attributes() {
            element.set_attr(key, text);
        }
        let old = self.file.elements().find(|(_, c)| c.is("campaignsettings"));
        match old.map(|(place, _)| place) {
            Some(place) => {
                self.file.fill(place, element);
            }
            None => self.file.push(element),
        }
    }

    /// The file's text.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut file = self.file.clone();
        file.set_attr("port", self.port.to_string());
        file.set_attr("queryport", self.query_port.to_string());
        file.set_attr("password", self.password.as_str());
        file.set_attr("HiddenSubs", self.hidden_subs.join(","));
        for &setting in Setting::ALL {
            if setting.def().scope != Scope::Karma {
                file.set_attr(setting.name(), self.get(setting).to_string());
            }
        }
        file.set_attr("DisabledMonsters", self.disabled_monsters.join(","));
        for (name, perks) in PERKS.into_iter().zip(&self.perks) {
            file.set_attr(name, perks.join(";"));
        }
        RawDocument::with_declaration(file).to_bytes()
    }

    /// Writes the file, never leaving half of one behind.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = path.with_extension("xml.new");
        std::fs::write(&new, self.to_bytes())?;
        std::fs::rename(&new, path)
    }

    /// A setting's value.
    #[must_use]
    pub fn get(&self, setting: Setting) -> &Value {
        &self.values[setting as usize]
    }

    /// Changes a setting. Returns false, changing nothing, if the value is of the wrong kind.
    pub fn set(&mut self, setting: Setting, value: Value) -> bool {
        let fits = matches!(
            (&value, setting.kind()),
            (Value::Bool(_), Kind::Bool)
                | (Value::Int(_), Kind::Int)
                | (Value::Float(_), Kind::Float)
                | (Value::Text(_), Kind::Text)
        );
        if fits {
            self.values[setting as usize] = value;
        }
        fits
    }

    /// A yes-or-no setting.
    #[must_use]
    pub fn on(&self, setting: Setting) -> bool {
        matches!(self.get(setting), Value::Bool(true))
    }

    /// A number.
    #[must_use]
    pub fn number(&self, setting: Setting) -> f32 {
        match self.get(setting) {
            Value::Int(v) => *v as f32,
            Value::Float(v) => *v,
            Value::Bool(_) | Value::Text(_) => 0.0,
        }
    }

    /// A whole number.
    #[must_use]
    pub fn int(&self, setting: Setting) -> i32 {
        match self.get(setting) {
            Value::Int(v) => *v,
            Value::Float(v) => *v as i32,
            Value::Bool(_) | Value::Text(_) => 0,
        }
    }

    /// Text (empty for the other kinds).
    #[must_use]
    pub fn text(&self, setting: Setting) -> &str {
        match self.get(setting) {
            Value::Text(v) => v,
            _ => "",
        }
    }

    /// Whether the option `setting` is set to `option`.
    #[must_use]
    pub fn is(&self, setting: Setting, option: &str) -> bool {
        self.text(setting).eq_ignore_ascii_case(option)
    }

    /// The number of the chosen option among `options` (0 if it is none of them).
    #[must_use]
    pub fn option(&self, setting: Setting, options: &[&str]) -> u8 {
        options
            .iter()
            .position(|o| self.is(setting, o))
            .and_then(|i| u8::try_from(i).ok())
            .unwrap_or(0)
    }

    /// How many players fit in.
    #[must_use]
    pub fn max_players(&self) -> u8 {
        self.int(Setting::MaxPlayers).clamp(1, MAX_PLAYERS) as u8
    }

    /// Updates a second.
    #[must_use]
    pub fn tick_rate(&self) -> i32 {
        self.int(Setting::TickRate).clamp(1, MAX_TICK_RATE)
    }

    /// The times of the event queue.
    #[must_use]
    pub fn event_times(&self) -> EventTimes {
        let seconds = |s| f64::from(self.number(s));
        EventTimes {
            update_interval: 1.0 / f64::from(self.tick_rate()),
            mid_round_sync: seconds(Setting::MinimumMidRoundSyncTimeout),
            round_start: seconds(Setting::RoundStartSyncDuration),
            removal: seconds(Setting::EventRemovalTime),
            old_received: seconds(Setting::OldReceivedEventKickTime),
            old: seconds(Setting::OldEventKickTime),
        }
    }
}

/// Settings the server sends and keeps, but does nothing with yet: a player who changes them has to
/// be told. Whoever gives one of them a meaning takes it off the list.
pub const WITHOUT_EFFECT: &[Setting] = &[
    Setting::DisableBotConversations,
    Setting::AllowFriendlyFire,
    Setting::AllowDragAndDropGive,
    Setting::KillableNPCs,
    Setting::DestructibleOutposts,
    Setting::LockAllDefaultWires,
    Setting::AllowDisguises,
    Setting::AllowImmediateItemDelivery,
    Setting::MaximumMoneyTransferRequest,
    Setting::LootedMoneyDestination,
    Setting::EnableDoSProtection,
    Setting::MaxPacketAmount,
];

/// The most kinds of extra cargo, and the most of a kind.
pub const MAX_CARGO: [usize; 2] = [20, 10];

/// The most players a server takes.
pub const MAX_PLAYERS: i32 = 16;
/// The most updates a second.
const MAX_TICK_RATE: i32 = 60;

/// `NetFlags` of the settings block.
mod flags {
    pub const PROPERTIES: u8 = 0x4;
    pub const MISC: u8 = 0x8;
    pub const LEVEL_SEED: u8 = 0x10;
    pub const HIDDEN_SUBS: u8 = 0x20;
}

/// A banned player, as an administrator sees them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BanRecord {
    /// The name.
    pub name: String,
    /// The number the ban is lifted by.
    pub id: u32,
    /// Hours until it ends; `None`: never.
    pub hours_left: Option<f64>,
    /// Why.
    pub reason: String,
    /// Address or account, for the owner only: whether it is an address, and its text.
    pub who: Option<(bool, String)>,
}

/// The settings block of a lobby update.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsUpdate {
    /// The play style's number.
    pub play_style: u8,
    /// How many players fit in.
    pub max_players: u8,
    /// Whether there is a password.
    pub has_password: bool,
    /// Whether the server is listed.
    pub public: bool,
    /// Whether the server sends files.
    pub file_transfers: bool,
    /// Updates a second.
    pub tick_rate: i32,
    /// Extra cargo and the perks of both teams, if they are part of the update.
    pub extras: Option<Extras>,
    /// The numbers (in the list of submarines) of the hidden ones, if part of the update.
    pub hidden_subs: Option<Vec<u16>>,
    /// The full settings, if they have changed.
    pub full: Option<FullSettings>,
}

/// Extra cargo and disembark perks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extras {
    /// Item identifiers and amounts.
    pub cargo: Vec<(String, u8)>,
    /// The perks of the coalition and of the separatists, by uint identifier.
    pub perks: [Vec<u32>; 2],
}

/// The part of the block with every setting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FullSettings {
    /// The settings sent, as raw pairs of number and value ([`ServerSettings::apply`]).
    pub properties: Vec<(u32, RawValue)>,
    /// Per monster species, sorted by the numbers of their identifiers: whether it appears.
    pub monsters: Vec<bool>,
    /// The bans, for clients that may see them: whether this client is the owner, and the list.
    pub bans: Option<(bool, Vec<BanRecord>)>,
}

/// A setting's value as it travels: its bytes, whatever they mean.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawValue(pub Vec<u8>);

/// Refuses a count that cannot fit in what is left of the message.
fn checked(count: usize, bits_each: usize, r: &BitReader) -> NetResult<usize> {
    if count.saturating_mul(bits_each) > r.bits_remaining() {
        return Err(NetError::Malformed(format!(
            "{count} entries in a settings block with {} bits left",
            r.bits_remaining()
        )));
    }
    Ok(count)
}

impl SettingsUpdate {
    /// Writes the block.
    pub fn write(&self, w: &mut BitWriter) {
        let mut parts = 0;
        if self.extras.is_some() {
            parts |= flags::PROPERTIES;
        }
        if self.hidden_subs.is_some() {
            parts |= flags::HIDDEN_SUBS;
        }
        w.write_byte(parts);
        w.write_byte(self.play_style);
        w.write_byte(self.max_players);
        w.write_bool(self.has_password);
        w.write_bool(self.public);
        w.write_bool(self.file_transfers);
        w.write_pad_bits();
        w.write_ranged_i32(self.tick_rate, 1, MAX_TICK_RATE);
        if let Some(extras) = &self.extras {
            w.write_u32(extras.cargo.len() as u32);
            for (item, amount) in &extras.cargo {
                w.write_string(item);
                w.write_byte(*amount);
            }
            for perks in &extras.perks {
                w.write_var_u32(perks.len() as u32);
                for &perk in perks {
                    w.write_u32(perk);
                }
            }
        }
        if let Some(hidden) = &self.hidden_subs {
            w.write_var_u32(hidden.len() as u32);
            for &index in hidden {
                w.write_u16(index);
            }
        }
        w.write_bool(self.full.is_some());
        w.write_pad_bits();
        if let Some(full) = &self.full {
            full.write(w);
        }
    }

    /// Reads the block.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let parts = r.read_byte()?;
        let mut update = Self {
            play_style: r.read_byte()?,
            max_players: r.read_byte()?,
            has_password: r.read_bool()?,
            public: r.read_bool()?,
            file_transfers: r.read_bool()?,
            ..Self::default()
        };
        r.read_pad_bits();
        update.tick_rate = r.read_ranged_i32(1, MAX_TICK_RATE)?;
        if parts & flags::PROPERTIES != 0 {
            let count = r.read_u32()? as usize;
            let mut extras = Extras::default();
            for _ in 0..checked(count, 16, r)? {
                extras.cargo.push((r.read_string()?, r.read_byte()?));
            }
            for perks in &mut extras.perks {
                let count = r.read_var_u32() as usize;
                for _ in 0..checked(count, 32, r)? {
                    perks.push(r.read_u32()?);
                }
            }
            update.extras = Some(extras);
        }
        if parts & flags::HIDDEN_SUBS != 0 {
            let count = r.read_var_u32() as usize;
            let count = checked(count, 16, r)?;
            update.hidden_subs = Some((0..count).map(|_| r.read_u16()).collect::<NetResult<_>>()?);
        }
        let full = r.read_bool()?;
        r.read_pad_bits();
        if full {
            update.full = Some(FullSettings::read(r)?);
        }
        Ok(update)
    }
}

impl FullSettings {
    fn write(&self, w: &mut BitWriter) {
        for (key, value) in &self.properties {
            w.write_u32(*key);
            w.write_var_u32(value.0.len() as u32);
            w.write_bytes(&value.0);
        }
        w.write_u32(0);
        w.write_var_u32(self.monsters.len() as u32);
        for &on in &self.monsters {
            w.write_bool(on);
        }
        w.write_pad_bits();
        w.write_bool(self.bans.is_some());
        if let Some((owner, bans)) = &self.bans {
            w.write_bool(*owner);
            w.write_pad_bits();
            w.write_var_u32(bans.len() as u32);
            for ban in bans {
                w.write_string(&ban.name);
                w.write_u32(ban.id);
                w.write_bool(ban.hours_left.is_some());
                w.write_pad_bits();
                if let Some(hours) = ban.hours_left {
                    w.write_f64(hours);
                }
                w.write_string(&ban.reason);
                if *owner {
                    let (address, text) = ban.who.clone().unwrap_or_default();
                    w.write_bool(address);
                    w.write_pad_bits();
                    w.write_string(&text);
                }
            }
        } else {
            w.write_pad_bits();
        }
    }

    fn read(r: &mut BitReader) -> NetResult<Self> {
        let mut full = Self::default();
        loop {
            let key = r.read_u32()?;
            if key == 0 {
                break;
            }
            let size = r.read_var_u32() as usize;
            full.properties.push((key, RawValue(r.read_bytes(size)?)));
        }
        let count = r.read_var_u32() as usize;
        for _ in 0..checked(count, 1, r)? {
            full.monsters.push(r.read_bool()?);
        }
        r.read_pad_bits();
        if r.read_bool()? {
            let owner = r.read_bool()?;
            r.read_pad_bits();
            let count = r.read_var_u32() as usize;
            let mut bans = Vec::new();
            for _ in 0..checked(count, 48, r)? {
                let mut ban = BanRecord {
                    name: r.read_string()?,
                    id: r.read_u32()?,
                    ..BanRecord::default()
                };
                let ends = r.read_bool()?;
                r.read_pad_bits();
                if ends {
                    ban.hours_left = Some(r.read_f64()?);
                }
                ban.reason = r.read_string()?;
                if owner {
                    let address = r.read_bool()?;
                    r.read_pad_bits();
                    ban.who = Some((address, r.read_string()?));
                }
                bans.push(ban);
            }
            full.bans = Some((owner, bans));
        } else {
            r.read_pad_bits();
        }
        Ok(full)
    }
}

/// What a client with the permission wants changed (`net-lobby.md` §5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsChange {
    /// Changed settings.
    pub properties: Vec<(u32, RawValue)>,
    /// All extra cargo. It is part of every message with settings, so without it a server takes
    /// it that there is none.
    pub cargo: Option<Vec<(String, u8)>>,
    /// Per monster species, in the order of [`FullSettings::monsters`]: whether it appears.
    pub monsters: Option<Vec<bool>>,
    /// All hidden submarines, by their numbers in the server's list.
    pub hidden_subs: Option<Vec<u16>>,
    /// A mission type to add.
    pub add_mission_type: String,
    /// A mission type to remove.
    pub remove_mission_type: String,
    /// A step of the traitor danger: −1, 0 or 1.
    pub traitor_danger: i8,
    /// A new level seed.
    pub level_seed: Option<String>,
    /// The numbers of the bans to lift.
    pub lifted_bans: Vec<u32>,
}

impl SettingsChange {
    /// Whether the part with the settings is needed.
    pub(crate) fn has_properties(&self) -> bool {
        let lists = self.cargo.is_some() || self.monsters.is_some();
        lists || !self.properties.is_empty() || !self.lifted_bans.is_empty()
    }

    /// Writes the change.
    pub fn write(&self, w: &mut BitWriter) {
        let misc = !self.add_mission_type.is_empty()
            || !self.remove_mission_type.is_empty()
            || self.traitor_danger != 0;
        let mut parts = 0;
        let properties = self.has_properties();
        for (on, flag) in [
            (properties, flags::PROPERTIES),
            (self.hidden_subs.is_some(), flags::HIDDEN_SUBS),
            (misc, flags::MISC),
            (self.level_seed.is_some(), flags::LEVEL_SEED),
        ] {
            if on {
                parts |= flag;
            }
        }
        w.write_byte(parts);
        if properties {
            let cargo = self.cargo.as_deref().unwrap_or_default();
            w.write_u32(cargo.len() as u32);
            for (item, amount) in cargo {
                w.write_string(item);
                w.write_byte(*amount);
            }
            w.write_u32(self.properties.len() as u32);
            for (key, value) in &self.properties {
                w.write_u32(*key);
                w.write_var_u32(value.0.len() as u32);
                w.write_bytes(&value.0);
            }
            w.write_bool(self.monsters.is_some());
            w.write_pad_bits();
            if let Some(monsters) = &self.monsters {
                w.write_var_u32(monsters.len() as u32);
                for &on in monsters {
                    w.write_bool(on);
                }
                w.write_pad_bits();
            }
            w.write_var_u32(self.lifted_bans.len() as u32);
            for &ban in &self.lifted_bans {
                w.write_u32(ban);
            }
        }
        if let Some(hidden) = &self.hidden_subs {
            w.write_var_u32(hidden.len() as u32);
            for &index in hidden {
                w.write_u16(index);
            }
        }
        if misc {
            w.write_string(&self.add_mission_type);
            w.write_string(&self.remove_mission_type);
            w.write_byte((self.traitor_danger.clamp(-1, 1) + 1) as u8);
            w.write_pad_bits();
        }
        if let Some(seed) = &self.level_seed {
            w.write_string(seed);
        }
    }

    /// Reads the change.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let parts = r.read_byte()?;
        let mut change = Self::default();
        if parts & flags::PROPERTIES != 0 {
            let count = r.read_u32()? as usize;
            let mut cargo = Vec::new();
            for _ in 0..checked(count, 16, r)? {
                cargo.push((r.read_string()?, r.read_byte()?));
            }
            change.cargo = Some(cargo);
            let count = r.read_u32()? as usize;
            for _ in 0..checked(count, 40, r)? {
                let key = r.read_u32()?;
                let size = r.read_var_u32() as usize;
                change.properties.push((key, RawValue(r.read_bytes(size)?)));
            }
            let monsters = r.read_bool()?;
            r.read_pad_bits();
            if monsters {
                let count = r.read_var_u32() as usize;
                let count = checked(count, 1, r)?;
                let monsters = (0..count).map(|_| r.read_bool());
                change.monsters = Some(monsters.collect::<NetResult<_>>()?);
                r.read_pad_bits();
            }
            let bans = r.read_var_u32() as usize;
            let bans = checked(bans, 32, r)?;
            change.lifted_bans = (0..bans).map(|_| r.read_u32()).collect::<NetResult<_>>()?;
        }
        if parts & flags::HIDDEN_SUBS != 0 {
            let count = r.read_var_u32() as usize;
            let count = checked(count, 16, r)?;
            change.hidden_subs = Some((0..count).map(|_| r.read_u16()).collect::<NetResult<_>>()?);
        }
        if parts & flags::MISC != 0 {
            change.add_mission_type = r.read_string()?;
            change.remove_mission_type = r.read_string()?;
            change.traitor_danger = r.read_byte()?.min(2) as i8 - 1;
            r.read_pad_bits();
        }
        if parts & flags::LEVEL_SEED != 0 {
            change.level_seed = Some(r.read_string()?);
        }
        Ok(change)
    }
}

impl ServerSettings {
    /// The settings `which`, ready to be sent.
    #[must_use]
    pub fn properties(&self, which: impl Iterator<Item = Setting>) -> Vec<(u32, RawValue)> {
        which
            .filter(|s| s.def().scope != Scope::Local)
            .map(|s| {
                let bytes = match self.get(s) {
                    Value::Int(v) => v.to_le_bytes().to_vec(),
                    Value::Float(v) => v.to_le_bytes().to_vec(),
                    v @ (Value::Bool(_) | Value::Text(_)) => v.to_string().into_bytes(),
                };
                (s.key(), RawValue(bytes))
            })
            .collect()
    }

    /// Takes over settings from a server (or a client that may change them).
    pub fn apply(&mut self, properties: &[(u32, RawValue)]) {
        for (key, value) in properties {
            let Some(setting) = Setting::of_key(*key) else {
                tracing::debug!("server settings: no setting {key:#x}");
                continue;
            };
            let bytes = value.0.as_slice();
            let value = match setting.kind() {
                Kind::Int => bytes
                    .try_into()
                    .map(i32::from_le_bytes)
                    .ok()
                    .map(Value::Int),
                Kind::Float => bytes
                    .try_into()
                    .map(f32::from_le_bytes)
                    .ok()
                    .map(Value::Float),
                kind @ (Kind::Bool | Kind::Text) => std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|t| Value::parse(kind, t)),
            };
            match value {
                Some(v) => {
                    self.set(setting, v);
                }
                None => tracing::warn!("server settings: a wrong value for {}", setting.name()),
            }
        }
    }

    /// Whether a number on the wire names a setting.
    #[must_use]
    pub fn knows(key: u32) -> bool {
        Setting::of_key(key).is_some()
    }

    /// The play style's number.
    #[must_use]
    pub fn play_style(&self) -> u8 {
        self.option(Setting::PlayStyle, &PLAY_STYLES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_keeps_what_it_had_and_takes_changes() {
        let text = br#"<?xml version="1.0" encoding="utf-8"?>
<serversettings port="27020" password="s3" HiddenSubs="A,B" Mystery="7" ServerName="My server"
  MaxPlayers="12" TickRate="abc" AllowSpectating="False" DisabledMonsters="Moloch">
  <campaignsettings PresetName="Hard" />
</serversettings>"#;
        let mut s = ServerSettings::parse(text).expect("parses");
        assert_eq!((s.port, s.max_players()), (27020, 12));
        assert_eq!(s.password, "s3");
        assert_eq!(s.text(Setting::ServerName), "My server");
        assert!(!s.on(Setting::AllowSpectating));
        assert_eq!(s.tick_rate(), 20, "a broken value keeps the default");
        assert_eq!(s.hidden_subs, ["A", "B"]);
        assert!(s.set(Setting::BotCount, Value::Int(4)));
        assert!(!s.set(Setting::BotCount, Value::Bool(true)));
        let again = ServerSettings::parse(&s.to_bytes()).expect("parses again");
        assert_eq!(again.int(Setting::BotCount), 4);
        assert_eq!(again.file.attr("Mystery"), Some("7"));
        let campaign = |s: &ServerSettings| {
            let of = s.file.child("campaignsettings");
            of.and_then(|c| c.attr("PresetName")).map(str::to_owned)
        };
        assert_eq!(campaign(&again).as_deref(), Some("Hard"));
        s.remember_campaign(&CampaignSettings::default());
        let last = ServerSettings::parse(&s.to_bytes()).expect("parses again");
        assert_eq!(campaign(&last).as_deref(), Some("Normal"));
        assert_eq!(again.disabled_monsters, ["Moloch"]);
        assert_eq!(again.values, s.values);
        assert!(again.file.attr("KarmaDecay").is_none());
    }

    #[test]
    fn no_two_settings_share_a_number() {
        let mut keys: Vec<u32> = Setting::ALL.iter().map(|s| s.key()).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn a_client_gets_the_servers_settings() {
        let mut server = ServerSettings::default();
        server.set(Setting::ServerName, Value::Text("Name".to_owned()));
        server.set(Setting::RespawnInterval, Value::Float(12.5));
        server.set(Setting::BotCount, Value::Int(3));
        server.set(Setting::AllowAFK, Value::Bool(false));
        let update = SettingsUpdate {
            play_style: 2,
            max_players: 8,
            has_password: true,
            public: false,
            file_transfers: true,
            tick_rate: 20,
            extras: Some(Extras {
                cargo: vec![("oxygentank".to_owned(), 3)],
                perks: [vec![7, 8], vec![]],
            }),
            hidden_subs: Some(vec![4]),
            full: Some(FullSettings {
                properties: server.properties(Setting::ALL.iter().copied()),
                monsters: vec![true, false, true],
                bans: Some((
                    true,
                    vec![BanRecord {
                        name: "X".to_owned(),
                        id: 3,
                        hours_left: Some(1.5),
                        reason: "why".to_owned(),
                        who: Some((true, "127.0.0.1".to_owned())),
                    }],
                )),
            }),
        };
        let mut w = BitWriter::new();
        update.write(&mut w);
        let bytes = w.finish();
        let read = SettingsUpdate::read(&mut BitReader::new(&bytes)).expect("reads");
        assert_eq!(read, update);
        let mut client = ServerSettings::default();
        client.apply(&read.full.expect("full").properties);
        assert_eq!(client.values, server.values);
        for cut in 0..bytes.len().min(400) {
            let _ = SettingsUpdate::read(&mut BitReader::new(&bytes[..cut]));
        }
    }
}
