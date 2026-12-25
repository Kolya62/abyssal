// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the server's settings window shows and reports.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::color::Color;
use crate::style::SpriteDef;

/// The value of a setting.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    /// Yes or no.
    Bool(bool),
    /// A whole number.
    Int(i32),
    /// A number.
    Float(f32),
    /// Text, or the name of an option.
    Text(String),
}

impl SettingValue {
    /// The same for the player: numbers of a slider may differ a little.
    pub(super) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => (a - b).abs() <= 1.0e-4 * a.abs().max(1.0),
            (Self::Text(a), Self::Text(b)) => a == b,
            _ => self == other,
        }
    }

    pub(super) fn number(&self) -> f32 {
        match self {
            Self::Int(v) => *v as f32,
            Self::Float(v) => *v,
            Self::Bool(_) | Self::Text(_) => 0.0,
        }
    }

    pub(super) fn on(&self) -> bool {
        matches!(self, Self::Bool(true))
    }

    pub(super) fn text(&self) -> &str {
        match self {
            Self::Text(v) => v,
            _ => "",
        }
    }
}

/// Settings by their names in the file.
pub type SettingValues = BTreeMap<&'static str, SettingValue>;

/// A ban.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BanView {
    /// Its number.
    pub id: u32,
    /// The player's name.
    pub name: String,
    /// Account or address, if the player may know it.
    pub who: Option<String>,
    /// When it ends, in local time; `None`: never.
    pub ends: Option<String>,
    /// Why, in the player's language.
    pub reason: String,
}

/// An item that can be additional cargo.
#[derive(Debug, Clone, PartialEq)]
pub struct CargoItem {
    /// Its identifier.
    pub identifier: String,
    /// Its name.
    pub name: String,
    /// Its picture.
    pub icon: Option<(SpriteDef, Color)>,
}

/// What never changes while the player is on a server.
#[derive(Debug, Clone, Default)]
pub struct ServerSettingsContent {
    /// Languages: the name in the settings, and the language's own name.
    pub languages: Vec<(String, String)>,
    /// Sets of karma rules by name.
    pub karma: Vec<(String, SettingValues)>,
    /// The items that can be additional cargo, sorted by name.
    pub cargo: Vec<CargoItem>,
    /// The monsters' names in the order of the server's list.
    pub monsters: Vec<String>,
}

/// The server's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerSettingsData {
    /// The settings.
    pub values: SettingValues,
    /// Per monster whether it appears.
    pub monsters: Vec<bool>,
    /// Additional cargo: identifiers and amounts.
    pub cargo: Vec<(String, u8)>,
    /// The bans.
    pub bans: Vec<BanView>,
    /// The player may change settings.
    pub may_edit: bool,
    /// The player may see the bans.
    pub may_see_bans: bool,
    /// The player may lift bans.
    pub may_unban: bool,
    /// A round is running.
    pub round_running: bool,
    /// Settings that are known to have no effect on this server.
    pub without_effect: Arc<Vec<&'static str>>,
}

/// What the player wants changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WantedSettings {
    /// Settings with their new values.
    pub values: Vec<(&'static str, SettingValue)>,
    /// All monsters, if one was changed.
    pub monsters: Option<Vec<bool>>,
    /// All additional cargo, if some was changed.
    pub cargo: Option<Vec<(String, u8)>>,
}

impl WantedSettings {
    pub(super) fn is_empty(&self) -> bool {
        self.values.is_empty() && self.monsters.is_none() && self.cargo.is_none()
    }
}

/// What the window reports.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerSettingsAction {
    /// Change settings.
    Change(WantedSettings),
    /// Lift the ban with this number.
    LiftBan(u32),
    /// Another password; empty: none.
    Password(String),
    /// The window wants to be closed.
    Close,
}

/// How a slider's value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// Label and percents.
    Percent,
    /// The percents have a place in the label.
    PercentIn,
    /// Label and a time.
    Time,
    /// Label, a colon and percents of 100.
    Hundred,
    /// The most packets: the least means "no limit".
    Packets,
    /// Label, a colon and a number with this many digits after the point.
    Digits(usize),
}

/// What a setting is changed with.
#[derive(Debug, Clone, Copy)]
pub(super) enum Control {
    /// A line that says what follows; the setting is not one.
    Header,
    /// A tick box.
    Tick,
    /// From, to, step.
    Slider([f32; 3], Shown),
    /// The options with the keys of their texts and tips.
    Options(&'static [(&'static str, &'static str, &'static str)]),
    /// Numbers with the keys of their texts (empty: the number itself).
    Numbers(&'static [(i32, &'static str)]),
    /// A number up to this.
    Number(u32),
    /// A drop-down with the options.
    Drop(&'static [(&'static str, &'static str)]),
}

/// A line of a tab.
#[derive(Debug, Clone, Copy)]
pub(super) struct RowSpec {
    /// The setting's name in the file.
    pub setting: &'static str,
    /// The key of its text.
    pub label: &'static str,
    /// The key of its tip.
    pub tip: &'static str,
    /// What it is changed with.
    pub control: Control,
}

const fn row(
    setting: &'static str,
    label: &'static str,
    tip: &'static str,
    control: Control,
) -> RowSpec {
    RowSpec {
        setting,
        label,
        tip,
        control,
    }
}

const fn head(label: &'static str) -> RowSpec {
    row("", label, "", Header)
}

use Control::{Drop, Header, Number, Numbers, Options, Slider, Tick};

const SELECTION: Control = Options(&[
    ("Manual", "Manual", ""),
    ("Random", "Random", ""),
    ("Vote", "Vote", ""),
]);
const RATIO: [f32; 3] = [0.5, 1.0, 0.1];

pub(super) const PLAY_STYLES: Control = Options(&[
    (
        "Serious",
        "servertag.Serious",
        "servertagdescription.Serious",
    ),
    ("Casual", "servertag.Casual", "servertagdescription.Casual"),
    (
        "Roleplay",
        "servertag.Roleplay",
        "servertagdescription.Roleplay",
    ),
    (
        "Rampage",
        "servertag.Rampage",
        "servertagdescription.Rampage",
    ),
    (
        "SomethingDifferent",
        "servertag.SomethingDifferent",
        "servertagdescription.SomethingDifferent",
    ),
]);

/// The first tab below name, message, play style and password.
pub(super) const IDENTITY: &[RowSpec] = &[
    row(
        "BanAfterWrongPassword",
        "ServerSettingsBanAfterWrongPassword",
        "",
        Tick,
    ),
    row(
        "MaxPasswordRetriesBeforeBan",
        "ServerSettingsPasswordRetriesBeforeBan",
        "",
        Number(10),
    ),
    row("MaxPlayers", "MaxPlayers", "", Number(16)),
];

/// The tab "general".
pub(super) const GENERAL: &[RowSpec] = &[
    head("serversettingscategory.roundmanagement"),
    row("AllowEndVoting", "ServerSettingsEndRoundVoting", "", Tick),
    row(
        "EndVoteRequiredRatio",
        "ServerSettingsEndRoundVotesRequired",
        "",
        Slider(RATIO, Shown::Percent),
    ),
    row(
        "SubSelectionMode",
        "ServerSettingsSubSelection",
        "",
        SELECTION,
    ),
    row(
        "ModeSelectionMode",
        "ServerSettingsModeSelection",
        "",
        SELECTION,
    ),
    row("AutoRestart", "AutoRestart", "", Tick),
    row(
        "AutoRestartInterval",
        "ServerSettingsAutoRestartDelay",
        "",
        Slider([10.0, 300.0, 10.0], Shown::Time),
    ),
    row(
        "StartWhenClientsReady",
        "ServerSettingsStartWhenClientsReady",
        "",
        Tick,
    ),
    row(
        "StartWhenClientsReadyRatio",
        "ServerSettingsStartWhenClientsReadyRatio",
        "",
        Slider(RATIO, Shown::PercentIn),
    ),
    row("RandomizeSeed", "ServerSettingsRandomizeSeed", "", Tick),
    head("gamemode.pvp"),
    row(
        "PvpTeamSelectionMode",
        "TeamSelectionMode",
        "TeamSelectionMode.tooltip",
        Options(&[
            (
                "PlayerPreference",
                "TeamSelectionMode.PlayerPreference",
                "TeamSelectionMode.PlayerPreference.tooltip",
            ),
            (
                "PlayerChoice",
                "TeamSelectionMode.PlayerChoice",
                "TeamSelectionMode.PlayerChoice.tooltip",
            ),
        ]),
    ),
    row(
        "PvpAutoBalanceThreshold",
        "AutoBalanceThreshold",
        "AutoBalanceThreshold.tooltip",
        Numbers(&[(0, "AutoBalanceThreshold.Off"), (1, ""), (2, ""), (3, "")]),
    ),
    head("serversettingsroundstab"),
    row(
        "VoiceChatEnabled",
        "ServerSettingsVoiceChatEnabled",
        "",
        Tick,
    ),
    row("AllowSpectating", "ServerSettingsAllowSpectating", "", Tick),
    row(
        "AllowAFK",
        "ServerSettingsAllowAFK",
        "ServerSettingsAllowAFK.tooltip",
        Tick,
    ),
    row(
        "LosMode",
        "LosEffect",
        "",
        Options(&[
            ("None", "LosModeNone", "LosModeNone.tooltip"),
            (
                "Transparent",
                "LosModeTransparent",
                "LosModeTransparent.tooltip",
            ),
            ("Opaque", "LosModeOpaque", "LosModeOpaque.tooltip"),
        ]),
    ),
    row(
        "ShowEnemyHealthBars",
        "ShowEnemyHealthBars",
        "",
        Options(&[
            ("ShowAll", "ShowEnemyHealthBars.ShowAll", ""),
            (
                "BossHealthBarsOnly",
                "ShowEnemyHealthBars.BossHealthBarsOnly",
                "",
            ),
            ("HideAll", "ShowEnemyHealthBars.HideAll", ""),
        ]),
    ),
    row(
        "DisableBotConversations",
        "ServerSettingsDisableBotConversations",
        "",
        Tick,
    ),
    head("serversettingscategory.misc"),
    row(
        "AllowFileTransfers",
        "ServerSettingsShareSubFiles",
        "",
        Tick,
    ),
    row("SaveServerLogs", "ServerSettingsSaveLogs", "", Tick),
    row(
        "NewCampaignDefaultSalary",
        "ServerSettingsNewCampaignDefaultSalary",
        "ServerSettingsNewCampaignDefaultSalaryToolTip",
        Slider([0.0, 100.0, 1.0], Shown::Hundred),
    ),
    row(
        "DisembarkPointAllowance",
        "serversettingsdisembarkpoints",
        "serversettingsdisembarkpointstooltip",
        Number(100),
    ),
];

/// The tick boxes in two columns at the top of the third tab.
pub(super) const GRIEFING_TICKS: &[RowSpec] = &[
    row(
        "AllowFriendlyFire",
        "ServerSettingsAllowFriendlyFire",
        "",
        Tick,
    ),
    row(
        "AllowDragAndDropGive",
        "ServerSettingsAllowDragAndDropGive",
        "",
        Tick,
    ),
    row("KillableNPCs", "ServerSettingsKillableNPCs", "", Tick),
    row(
        "DestructibleOutposts",
        "ServerSettingsDestructibleOutposts",
        "",
        Tick,
    ),
    row(
        "LockAllDefaultWires",
        "ServerSettingsLockAllDefaultWires",
        "",
        Tick,
    ),
    row("AllowRewiring", "ServerSettingsAllowRewiring", "", Tick),
    row(
        "AllowLinkingWifiToChat",
        "ServerSettingsAllowWifiChat",
        "",
        Tick,
    ),
    row("AllowDisguises", "ServerSettingsAllowDisguises", "", Tick),
    row(
        "AllowImmediateItemDelivery",
        "ServerSettingsImmediateItemDelivery",
        "",
        Tick,
    ),
];

/// The rest of the third tab down to karma.
pub(super) const GRIEFING: &[RowSpec] = &[
    row("AllowVoteKick", "ServerSettingsAllowVoteKick", "", Tick),
    row(
        "KickVoteRequiredRatio",
        "ServerSettingsKickVotesRequired",
        "",
        Slider(RATIO, Shown::Percent),
    ),
    row(
        "AutoBanTime",
        "ServerSettingsAutobanTime",
        "ServerSettingsAutobanTime.Tooltip",
        Slider([0.0, 86_400.0, 900.0], Shown::Time),
    ),
    row(
        "MaximumMoneyTransferRequest",
        "serversettingsmaximumtransferrequest",
        "serversettingsmaximumtransferrequesttooltip",
        Number(1_073_741_823),
    ),
    row(
        "LootedMoneyDestination",
        "serversettingslootedmoneydestination",
        "serversettingslootedmoneydestinationtooltip",
        Drop(&[
            ("Bank", "lootedmoneydestination.bank"),
            ("Wallet", "lootedmoneydestination.wallet"),
        ]),
    ),
    row(
        "EnableDoSProtection",
        "ServerSettingsEnableDoSProtection",
        "ServerSettingsEnableDoSProtectionTooltip",
        Tick,
    ),
    row(
        "MaxPacketAmount",
        "ServerSettingsMaxPacketAmount",
        "ServerSettingsMaxPacketAmountTooltip",
        Slider([1200.0, 10_000.0, 8.8], Shown::Packets),
    ),
    row("", "Karma", "KarmaExplanation", Header),
    row(
        "KarmaEnabled",
        "ServerSettingsUseKarma",
        "KarmaExplanation",
        Tick,
    ),
];

macro_rules! karma {
    ($name:literal, $control:expr) => {
        row(
            $name,
            concat!("Karma.", $name),
            concat!("Karma.", $name, "ToolTip"),
            $control,
        )
    };
}
const PART: Control = Slider([0.0, 1.0, 0.01], Shown::Digits(2));
const HALF: Control = Slider([0.0, 0.5, 0.01], Shown::Digits(2));
const FIFTY: Control = Slider([0.0, 50.0, 1.0], Shown::Digits(0));
const THIRTY: Control = Slider([0.0, 30.0, 1.0], Shown::Digits(0));
const TEN: Control = Slider([0.0, 10.0, 0.05], Shown::Digits(2));

/// The rules of karma. Those whose text the game does not have are left out.
pub(super) const KARMA: &[RowSpec] = &[
    karma!("ResetKarmaBetweenRounds", Tick),
    karma!(
        "KickBanThreshold",
        Slider([0.0, 40.0, 1.0], Shown::Digits(0))
    ),
    karma!("KicksBeforeBan", Number(10)),
    karma!("HerpesThreshold", FIFTY),
    karma!("KarmaDecay", HALF),
    karma!(
        "KarmaDecayThreshold",
        Slider([50.0, 100.0, 1.0], Shown::Digits(0))
    ),
    karma!("KarmaIncrease", HALF),
    karma!("KarmaIncreaseThreshold", FIFTY),
    head("Karma.PositiveActions"),
    karma!("StructureRepairKarmaIncrease", PART),
    karma!("HealFriendlyKarmaIncrease", PART),
    karma!("DamageEnemyKarmaIncrease", PART),
    karma!("ItemRepairKarmaIncrease", PART),
    karma!("ExtinguishFireKarmaIncrease", TEN),
    karma!("BallastFloraKarmaIncrease", PART),
    head("Karma.NegativeActions"),
    karma!("StructureDamageKarmaDecrease", PART),
    karma!("DamageFriendlyKarmaDecrease", PART),
    karma!("StunFriendlyKarmaDecrease", PART),
    karma!(
        "StunFriendlyKarmaDecreaseThreshold",
        Slider([0.0, 10.0, 1.0], Shown::Digits(0))
    ),
    karma!(
        "ReactorMeltdownKarmaDecrease",
        Slider([0.0, 100.0, 1.0], Shown::Digits(0))
    ),
    karma!("ReactorOverheatKarmaDecrease", TEN),
    karma!("AllowedWireDisconnectionsPerMinute", Number(20)),
    karma!(
        "WireDisconnectionKarmaDecrease",
        Slider([0.0, 20.0, 0.5], Shown::Digits(1))
    ),
    karma!("SpamFilterKarmaDecrease", THIRTY),
    karma!("DangerousItemStealKarmaDecrease", THIRTY),
    karma!("DangerousItemStealBots", Tick),
    karma!(
        "DangerousItemContainKarmaDecrease",
        Slider([0.0, 30.0, 0.5], Shown::Digits(1))
    ),
    karma!("IsDangerousItemContainKarmaDecreaseIncremental", Tick),
    karma!(
        "MaxDangerousItemContainKarmaDecrease",
        Slider([0.0, 100.0, 1.0], Shown::Digits(0))
    ),
];
