// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the lobby shows and what the player does in it, free of anything
//! about the network: the caller fills [`LobbyData`] from its session and
//! carries out the [`LobbyAction`]s.
//! Rules: `docs/specs/net-lobby-screen.md`.

use std::path::Path;
use std::sync::Arc;

use abyssal_config::campaign::{CampaignPresets, CampaignSettings};
use abyssal_content::characters::appearance::HeadChoice;
use abyssal_content::crew::StartItemSet;
use abyssal_formats::save::SaveRecord;

use crate::color::Color;
use crate::screens::host_server::PlayStyle;
use crate::screens::load_game::PackageInfo;
use crate::screens::new_game::{CrewArt, SubEntry};
use crate::style::SpriteDef;
use crate::ui::UiSound;

/// Bots and traitor player counts go up to this (§6).
pub const MAX_PLAYERS: u8 = 16;

/// What the lobby needs of the enabled content; it stays the same while the
/// screen is open.
#[derive(Debug, Clone, Default)]
pub struct LobbyContent {
    /// Jobs that can be chosen: not hidden, at least one player may take them.
    pub jobs: Vec<LobbyJob>,
    /// Human heads, attachments, colours and their textures.
    pub art: Option<Arc<CrewArt>>,
    /// `Content/UI/InventoryUIAtlas.png`, resolved: the slots behind the
    /// items of a job's preview.
    pub inventory_atlas: Option<Arc<Path>>,
    /// Names of the event difficulties, by rising difficulty (§6).
    pub difficulties: Vec<String>,
    /// Biomes to choose from (without `Random` and the last one).
    pub biomes: Vec<Choice>,
    /// The disembark perks as they are listed: by category, place and cost.
    pub perks: Vec<LobbyPerk>,
    /// Presets and definitions of campaign settings (§5.1).
    pub presets: Arc<CampaignPresets>,
    /// What a campaign can begin with.
    pub item_sets: Vec<StartItemSet>,
    /// The enabled packages, for the checks of saves.
    pub packages: Vec<PackageInfo>,
    /// The machine's UTC offset in seconds, for the times of saves.
    pub utc_offset: i64,
}

/// A disembark perk (§7.2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyPerk {
    /// Identifier.
    pub identifier: String,
    /// Its number in messages.
    pub number: u32,
    /// Shown name.
    pub name: String,
    /// What it does.
    pub description: String,
    /// What it is listed under.
    pub category: String,
    /// The shown name of that.
    pub category_name: String,
    /// The points it costs.
    pub cost: i32,
    /// The perk that has to be chosen first.
    pub prerequisite: Option<String>,
    /// The perks that cannot be chosen with it.
    pub exclusive: Vec<String>,
    /// It does nothing in a round without submarines.
    pub needs_submarine: bool,
}

/// The perks chosen on the server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PerksView {
    /// The numbers of the perks of the coalition and of the separatists.
    pub chosen: [Vec<u32>; 2],
    /// The points a team may spend.
    pub allowance: i32,
    /// I may choose for my team.
    pub may_choose: bool,
    /// The chosen mode and missions have no use for perks that need a submarine.
    pub useless: bool,
}

/// An entry of a dropdown: what is reported and what is shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choice {
    /// Identifier.
    pub identifier: String,
    /// Shown name.
    pub name: String,
}

/// A job of the job page (§8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LobbyJob {
    /// Identifier.
    pub identifier: String,
    /// `uicolor`.
    pub color: Color,
    /// Item sets, in order.
    pub variants: Vec<JobVariantView>,
    /// Skill identifier and starting levels (from, to).
    pub skills: Vec<(String, [i32; 2])>,
}

/// One item set of a job.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobVariantView {
    /// The outfit's inventory icon.
    pub outfit: Option<SpriteDef>,
    /// The items shown in the preview.
    pub items: Vec<JobItemView>,
}

/// An item of a job's item set.
#[derive(Debug, Clone, PartialEq)]
pub struct JobItemView {
    /// Shown name.
    pub name: String,
    /// Inventory icon, else the sprite.
    pub icon: Option<SpriteDef>,
    /// How many.
    pub count: i32,
}

/// Everything the lobby shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LobbyData {
    /// The server.
    pub server: ServerView,
    /// The picture behind the panels: the portrait of the location type
    /// chosen by the level seed.
    pub background: Option<Arc<Path>>,
    /// Multiplayer modes, in the order the network numbers them.
    pub modes: Vec<LobbyMode>,
    /// The mode the server has set.
    pub selected_mode: usize,
    /// The server's submarines that are not hidden, shuttles included.
    pub subs: Vec<LobbySub>,
    /// Index into `subs` of the chosen submarine.
    pub selected_sub: Option<usize>,
    /// The second team's submarine (PvP).
    pub selected_enemy_sub: Option<usize>,
    /// The respawn shuttle.
    pub selected_shuttle: Option<usize>,
    /// Starting money of the campaign being set up (prices above it are
    /// red).
    pub starting_money: i32,
    /// Mission types players can choose.
    pub mission_types: Vec<LobbyMissionType>,
    /// Outposts that fit the chosen mission types (none: no choice shown).
    pub outposts: Vec<Choice>,
    /// The settings shown.
    pub settings: LobbySettings,
    /// The disembark perks.
    pub perks: PerksView,
    /// Connected players.
    pub clients: Vec<LobbyClient>,
    /// How many of them play in each team (PvP).
    pub team_sizes: [i32; 2],
    /// Chat lines, oldest first; the caller may drop old ones.
    pub chat: Vec<LobbyChatLine>,
    /// My character and choices.
    pub me: MyCharacter,
    /// What I may do.
    pub may: LobbyPermissions,
    /// I own the server.
    pub owner: bool,
    /// A round is running.
    pub round_running: bool,
    /// A campaign is set up on the server.
    pub campaign_running: bool,
    /// I may begin, load and leave a campaign.
    pub may_set_up: bool,
    /// The campaigns the server has saved, once it has offered them.
    pub saves: Option<Arc<Vec<SaveRecord>>>,
    /// A file being downloaded.
    pub transfer: Option<FileTransfer>,
    /// The microphone.
    pub microphone: Microphone,
    /// The rights there are.
    pub rights: Arc<RightsView>,
    /// The lines of the server's log, oldest first.
    pub log: Arc<Vec<LogLine>>,
}

impl LobbyData {
    /// Identifier of the selected mode.
    pub fn mode(&self) -> &str {
        self.modes
            .get(self.selected_mode)
            .map_or("", |m| m.identifier.as_str())
    }

    /// The mode is PvP.
    pub fn is_pvp(&self) -> bool {
        self.mode().eq_ignore_ascii_case("pvp")
    }

    /// The mode is the campaign.
    pub fn is_campaign(&self) -> bool {
        self.mode().eq_ignore_ascii_case("multiplayercampaign")
    }

    /// I can begin or load a campaign now (§5.1).
    pub fn setting_up(&self) -> bool {
        self.is_campaign() && !self.campaign_running && self.may_set_up && self.saves.is_some()
    }

    /// The mode has mission types to choose.
    pub fn has_missions(&self) -> bool {
        self.is_pvp() || self.mode().eq_ignore_ascii_case("mission")
    }
}

/// The server's banner (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct ServerView {
    /// Name.
    pub name: String,
    /// Welcome message.
    pub message: String,
    /// Play style.
    pub play_style: PlayStyle,
    /// Listed publicly.
    pub public: bool,
    /// Tags.
    pub tags: ServerTags,
    /// One of my favourites.
    pub favorite: bool,
}

impl Default for ServerView {
    fn default() -> Self {
        Self {
            name: String::new(),
            message: String::new(),
            play_style: PlayStyle::Casual,
            public: false,
            tags: ServerTags::default(),
            favorite: false,
        }
    }
}

/// The settings shown as icons (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServerTags {
    /// Karma is on.
    pub karma: bool,
    /// The traitor probability is above 0.
    pub traitors: bool,
    /// Voice chat is on.
    pub voip: bool,
    /// Friendly fire is on.
    pub friendly_fire: bool,
    /// Packages other than vanilla and the DLCs are enabled.
    pub modded: bool,
}

impl ServerTags {
    /// The tags in display order, as the styles and texts name them.
    pub fn names(self) -> [String; 5] {
        let tag = |name: &str, on: bool| format!("{name}.{}", if on { "True" } else { "False" });
        [
            tag("Karma", self.karma),
            tag("Traitors", self.traitors),
            tag("VoIP", self.voip),
            tag("FriendlyFire", self.friendly_fire),
            tag("Modded", self.modded),
        ]
    }
}

/// A game mode (§3).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyMode {
    /// Identifier (`sandbox`, `mission`, `pvp`, `multiplayercampaign`).
    pub identifier: String,
    /// Name; empty = the game's text for the identifier.
    pub name: String,
    /// Description; empty = the game's text.
    pub description: String,
    /// Votes for it.
    pub votes: u32,
}

impl LobbyMode {
    /// A mode with the game's own texts.
    pub fn new(identifier: &str) -> Self {
        Self {
            identifier: identifier.to_owned(),
            ..Self::default()
        }
    }
}

/// What the network knows a submarine by.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct SubKey {
    /// Internal name.
    pub name: String,
    /// MD5 hash as text.
    pub hash: String,
}

/// Is the server's submarine here too?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubStatus {
    /// The same file.
    #[default]
    Installed,
    /// A submarine of that name with other contents.
    Mismatch,
    /// None of that name.
    Missing,
}

/// A submarine of the server (§4).
#[derive(Debug, Clone, Default)]
pub struct LobbySub {
    /// Name and hash.
    pub key: SubKey,
    /// Shown name; empty = the game's text for the name, else the name.
    pub display_name: String,
    /// Class as the texts name it (`Scout`, `Attack`, `Transport`,
    /// `Undefined`).
    pub class: String,
    /// Tier.
    pub tier: i32,
    /// Price in marks.
    pub price: i32,
    /// A shuttle.
    pub shuttle: bool,
    /// Suits the campaign.
    pub campaign_compatible: bool,
    /// The local file against the server's.
    pub status: SubStatus,
    /// Packages it needs that are not enabled here.
    pub missing_packages: Vec<String>,
    /// Accent colour of its package (`None`: vanilla).
    pub accent: Option<Color>,
    /// Name of its package, for the tool tip (empty: vanilla).
    pub package: String,
    /// The local file, for the preview.
    pub local: Option<Arc<SubEntry>>,
    /// Votes for it (in PvP: of the first team).
    pub votes: u32,
    /// Votes of the second team (PvP).
    pub votes_team2: u32,
}

impl PartialEq for LobbySub {
    fn eq(&self, o: &Self) -> bool {
        self.same_entry(o) && self.votes == o.votes && self.votes_team2 == o.votes_team2
    }
}

impl LobbySub {
    /// Equal but for the votes: its row need not be built again.
    pub(super) fn same_entry(&self, o: &Self) -> bool {
        let same_file = match (&self.local, &o.local) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        same_file
            && self.key == o.key
            && self.display_name == o.display_name
            && self.class == o.class
            && self.tier == o.tier
            && self.price == o.price
            && self.shuttle == o.shuttle
            && self.campaign_compatible == o.campaign_compatible
            && self.status == o.status
            && self.missing_packages == o.missing_packages
            && self.accent == o.accent
            && self.package == o.package
    }
}

/// A mission type (§5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LobbyMissionType {
    /// Identifier.
    pub identifier: String,
    /// Usable in the mission mode.
    pub coop: bool,
    /// Usable in PvP.
    pub pvp: bool,
    /// Accent colour of the package it comes from (`None`: vanilla).
    pub accent: Option<Color>,
    /// Ticked.
    pub selected: bool,
}

/// When dead players come back (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RespawnMode {
    /// During the round.
    #[default]
    MidRound,
    /// In the next round.
    BetweenRounds,
    /// Never with the same character (campaign).
    Permadeath,
}

impl RespawnMode {
    /// All modes, in carousel order.
    pub const ALL: [Self; 3] = [Self::MidRound, Self::BetweenRounds, Self::Permadeath];

    /// The name in the text keys.
    pub fn name(self) -> &'static str {
        match self {
            Self::MidRound => "MidRound",
            Self::BetweenRounds => "BetweenRounds",
            Self::Permadeath => "Permadeath",
        }
    }
}

/// How the bot count is meant (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BotSpawnMode {
    /// So many bots.
    #[default]
    Normal,
    /// Bots until the crew has so many members.
    Fill,
}

/// Values of the lobby's settings (§6, §7).
#[derive(Debug, Clone, PartialEq)]
pub struct LobbySettings {
    /// Level seed.
    pub level_seed: String,
    /// Difficulty, 0–100.
    pub difficulty: f32,
    /// Biome identifier (`Random`).
    pub biome: String,
    /// Outpost identifier (`Random`).
    pub outpost: String,
    /// Bots.
    pub bot_count: u8,
    /// Meaning of the bot count.
    pub bot_spawn_mode: BotSpawnMode,
    /// Traitor probability, 0–1.
    pub traitor_probability: f32,
    /// Highest traitor danger, 1–3.
    pub traitor_danger: u8,
    /// Players needed for traitors.
    pub traitors_min_players: u8,
    /// Respawn mode.
    pub respawn_mode: RespawnMode,
    /// Respawn with the shuttle.
    pub use_shuttle: bool,
    /// Seconds between respawns.
    pub respawn_interval: f32,
    /// Part of the players that has to be dead, 0–1.
    pub min_respawn_ratio: f32,
    /// Seconds the shuttle may take (0 = no limit).
    pub max_transport_time: f32,
    /// Percent of the skills lost by dying.
    pub skill_loss_on_death: f32,
    /// Percent more lost by an immediate respawn.
    pub skill_loss_on_respawn: f32,
    /// Percent of the hiring price a new character costs.
    pub replace_cost: f32,
    /// Dead players may take over bots.
    pub allow_bot_takeover: bool,
    /// Ironman.
    pub ironman: bool,
    /// Automatic restart.
    pub auto_restart: bool,
    /// Seconds until the next round starts by itself (0 = not counting), as
    /// the server last said; the screen counts down on its own.
    pub restart_countdown: f32,
    /// Submarines are voted for.
    pub vote_subs: bool,
    /// Modes are voted for.
    pub vote_modes: bool,
    /// Spectating is allowed.
    pub allow_spectating: bool,
    /// Being away is allowed.
    pub allow_afk: bool,
    /// Votes to kick are allowed.
    pub allow_vote_kick: bool,
    /// Score that wins (PvP).
    pub pvp_win_score: i32,
    /// Stun resistance, 0–1 (PvP).
    pub pvp_stun_resist: f32,
    /// Opponents are tracked (PvP).
    pub pvp_track_opponent: bool,
    /// Monsters spawn (PvP).
    pub pvp_spawn_monsters: bool,
    /// Wrecks spawn (PvP).
    pub pvp_spawn_wrecks: bool,
    /// Players choose their team; otherwise they state a preference (PvP).
    pub pvp_players_choose: bool,
    /// Largest difference between the teams, 0 = any (PvP).
    pub pvp_balance_threshold: i32,
}

impl Default for LobbySettings {
    fn default() -> Self {
        Self {
            level_seed: String::new(),
            difficulty: 20.0,
            biome: RANDOM.to_owned(),
            outpost: RANDOM.to_owned(),
            bot_count: 0,
            bot_spawn_mode: BotSpawnMode::Normal,
            traitor_probability: 0.0,
            traitor_danger: 1,
            traitors_min_players: 1,
            respawn_mode: RespawnMode::MidRound,
            use_shuttle: true,
            respawn_interval: 300.0,
            min_respawn_ratio: 0.2,
            max_transport_time: 180.0,
            skill_loss_on_death: 0.0,
            skill_loss_on_respawn: 0.0,
            replace_cost: 100.0,
            allow_bot_takeover: true,
            ironman: false,
            auto_restart: false,
            restart_countdown: 0.0,
            vote_subs: false,
            vote_modes: false,
            allow_spectating: true,
            allow_afk: true,
            allow_vote_kick: true,
            pvp_win_score: 100,
            pvp_stun_resist: 0.0,
            pvp_track_opponent: false,
            pvp_spawn_monsters: true,
            pvp_spawn_wrecks: true,
            pvp_players_choose: false,
            pvp_balance_threshold: 0,
        }
    }
}

/// The identifier of a random biome or outpost.
pub const RANDOM: &str = "Random";

/// A team in PvP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Team {
    /// None chosen.
    #[default]
    None,
    /// The coalition.
    Team1,
    /// The separatists.
    Team2,
}

/// Is a player's voice off?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Muted {
    /// No.
    #[default]
    No,
    /// By me.
    Locally,
    /// By the server.
    Globally,
}

/// A connected player (§9).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LobbyClient {
    /// Session id.
    pub id: u8,
    /// Name.
    pub name: String,
    /// Identifier of the job preferred most.
    pub job: Option<String>,
    /// Preferred team (PvP).
    pub team: Team,
    /// Voice state.
    pub muted: Muted,
    /// How loud I hear them, 0–2 (1 = as they are).
    pub volume: f32,
    /// Karma, when I may see it.
    pub karma: Option<f32>,
    /// Ping in milliseconds, when known.
    pub ping: Option<u32>,
    /// Plays in the running round.
    pub in_game: bool,
    /// Owns the server (not shown, as in the original).
    pub owner: bool,
    /// It is me.
    pub me: bool,
    /// Ready to start.
    pub ready: bool,
    /// Spectates.
    pub spectating: bool,
    /// Downloads files from the server.
    pub downloading: bool,
    /// Can be kicked and banned at all (the owner and the staff cannot).
    pub can_be_kicked: bool,
    /// What they may do (the bits of [`RightsView::flags`]).
    pub flags: u32,
    /// The console commands they may use, sorted.
    pub commands: Vec<String>,
}

/// How a player sounds right now (`net-voice.md` §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LobbyVoice {
    /// Session id.
    pub client: u8,
    /// 0–1.
    pub amplitude: f32,
    /// Something of them has just come (or is being sent, if it is me).
    pub speaks: bool,
}

/// What stands before a chat line's sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatPrefix {
    /// Nothing.
    #[default]
    None,
    /// The mark of private messages.
    Private,
    /// The mark of team messages.
    Team,
}

/// A line of the chat (§9).
#[derive(Debug, Clone, PartialEq)]
pub struct LobbyChatLine {
    /// Rises with every line; lines up to the last shown one are not added
    /// again.
    pub id: u64,
    /// `HH:mm`.
    pub time: String,
    /// Mark before the sender.
    pub prefix: ChatPrefix,
    /// Sender (may be empty).
    pub sender: String,
    /// Text.
    pub text: String,
    /// Colour of the message type.
    pub color: Color,
    /// Sound of the message type.
    pub sound: Option<UiSound>,
}

/// A look by the tags and list indices the network and the settings use
/// (index 0 = nothing).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Appearance {
    /// Tags of the head preset.
    pub tags: Vec<String>,
    /// Hair.
    pub hair: i32,
    /// Beard.
    pub beard: i32,
    /// Moustache.
    pub moustache: i32,
    /// Face attachment.
    pub face_attachment: i32,
    /// Hair colour.
    pub hair_color: [u8; 4],
    /// Beard and moustache colour.
    pub facial_hair_color: [u8; 4],
    /// Skin colour.
    pub skin_color: [u8; 4],
}

/// A preferred job and its item set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct JobChoice {
    /// Job identifier.
    pub identifier: String,
    /// Item set, from 0.
    pub variant: usize,
}

/// The character I have in the campaign: it cannot be changed, only given up
/// (`net-campaign.md` §14.4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeptCharacter {
    /// Name.
    pub name: String,
    /// The head.
    pub head: Option<HeadChoice>,
    /// Name of the job.
    pub job: String,
    /// Names and levels of the skills.
    pub skills: Vec<(String, f32)>,
    /// It is dead for good; `Some(true)`: and so am I (ironman mode).
    pub dead: Option<bool>,
    /// I may give it up for a new one.
    pub replaceable: bool,
}

/// My character and what I chose (§8).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MyCharacter {
    /// Name.
    pub name: String,
    /// Look.
    pub appearance: Appearance,
    /// Preferred jobs, the most wanted first (at most 3).
    pub jobs: Vec<JobChoice>,
    /// Team (PvP).
    pub team: Team,
    /// I spectate.
    pub spectate: bool,
    /// I am away.
    pub afk: bool,
    /// I am ready.
    pub ready: bool,
    /// Changes wait for the end of the round.
    pub changes_pending: bool,
    /// The character I have in the campaign.
    pub kept: Option<Box<KeptCharacter>>,
}

/// What I may do on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LobbyPermissions {
    /// Select submarines.
    pub select_sub: bool,
    /// Select the mode.
    pub select_mode: bool,
    /// Change settings.
    pub manage_settings: bool,
    /// Start and end rounds.
    pub manage_round: bool,
    /// Kick.
    pub kick: bool,
    /// Ban.
    pub ban: bool,
    /// Lift bans.
    pub unban: bool,
    /// Change what others may do.
    pub manage_permissions: bool,
    /// Read the server's log.
    pub server_log: bool,
}

/// A line of the server's log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LogLine {
    /// A number that grows.
    pub id: u64,
    /// When it came.
    pub time: String,
    /// What it is about: its place among the kinds of `net-admin.md` §8.
    pub kind: usize,
    /// The line.
    pub text: String,
}

/// A set of rights with a name (`net-admin.md` §1.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RankView {
    /// The name in the file, and the end of the keys of its texts.
    pub name: String,
    /// What it is good for, if the game has no text for it.
    pub description: String,
    /// The bits.
    pub flags: u32,
    /// The console commands, sorted.
    pub commands: Vec<String>,
}

/// The rights there are on a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RightsView {
    /// The bits and their names.
    pub flags: Vec<(u32, String)>,
    /// The ranks.
    pub ranks: Vec<RankView>,
    /// The console commands with what is known about them.
    pub commands: Vec<(String, Option<String>)>,
}

/// A file on its way here (§10).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileTransfer {
    /// Title line.
    pub title: String,
    /// Text on the bar (`1.2 / 3.4 MB`).
    pub progress_text: String,
    /// Part received, 0–1.
    pub progress: f32,
}

/// State of the microphone icon (§9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Microphone {
    /// There is no device.
    #[default]
    Unavailable,
    /// Voice chat is off.
    Disabled,
    /// It works.
    Enabled,
}

impl Microphone {
    /// Style of the icon.
    pub(super) fn style(self) -> &'static str {
        match self {
            Self::Unavailable => "GUIMicrophoneUnavailable",
            Self::Disabled => "GUIMicrophoneDisabled",
            Self::Enabled => "GUIMicrophoneEnabled",
        }
    }
}

/// A changed setting and its new value.
#[derive(Debug, Clone, PartialEq)]
pub enum LobbySetting {
    /// Level seed.
    LevelSeed(String),
    /// Difficulty, 0–100.
    Difficulty(f32),
    /// Biome identifier.
    Biome(String),
    /// Outpost identifier.
    Outpost(String),
    /// Bots.
    BotCount(u8),
    /// Meaning of the bot count.
    BotSpawnMode(BotSpawnMode),
    /// Traitor probability, 0–1.
    TraitorProbability(f32),
    /// Step of the highest traitor danger: −1 or 1 (the server clamps).
    TraitorDangerStep(i32),
    /// Players needed for traitors.
    TraitorsMinPlayers(u8),
    /// Respawn mode.
    RespawnMode(RespawnMode),
    /// Respawn with the shuttle.
    UseShuttle(bool),
    /// Seconds between respawns.
    RespawnInterval(f32),
    /// Part of the players that has to be dead.
    MinRespawnRatio(f32),
    /// Seconds the shuttle may take (0 = no limit).
    MaxTransportTime(f32),
    /// Percent of the skills lost by dying.
    SkillLossOnDeath(f32),
    /// Percent more lost by an immediate respawn.
    SkillLossOnRespawn(f32),
    /// Percent of the hiring price a new character costs.
    ReplaceCost(f32),
    /// Dead players may take over bots.
    AllowBotTakeover(bool),
    /// Ironman.
    Ironman(bool),
    /// Automatic restart.
    AutoRestart(bool),
    /// Score that wins (PvP).
    PvpWinScore(i32),
    /// Stun resistance (PvP).
    PvpStunResist(f32),
    /// Opponents are tracked (PvP).
    PvpTrackOpponent(bool),
    /// Monsters spawn (PvP).
    PvpSpawnMonsters(bool),
    /// Wrecks spawn (PvP).
    PvpSpawnWrecks(bool),
}

/// How long a ban lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BanDuration {
    /// Days, 0–1000.
    pub days: u32,
    /// Hours, 0–24.
    pub hours: u32,
}

/// What the player did.
#[derive(Debug, Clone, PartialEq)]
pub enum LobbyAction {
    /// Ask for this submarine.
    SelectSub {
        /// Which.
        sub: SubKey,
        /// For the second team (PvP).
        enemy: bool,
    },
    /// Vote for this submarine.
    VoteSub(SubKey),
    /// Ask for this respawn shuttle.
    SelectShuttle(SubKey),
    /// Show the full-screen preview of this submarine.
    PreviewSub(SubKey),
    /// Ask for this mode (index into [`LobbyData::modes`]).
    SelectMode(usize),
    /// Vote for this mode.
    VoteMode(usize),
    /// Add a mission type.
    AddMissionType(String),
    /// Remove a mission type.
    RemoveMissionType(String),
    /// Change a setting.
    Setting(LobbySetting),
    /// My new name (already cleaned).
    Name(String),
    /// My new look.
    Appearance(Box<Appearance>),
    /// My jobs, the most wanted first.
    Jobs(Vec<JobChoice>),
    /// My team (PvP).
    Team(Team),
    /// Another character than the one I have in the campaign.
    GiveUpCharacter,
    /// Other perks for a team.
    Perks {
        /// 0: the coalition, 1: the separatists.
        team: usize,
        /// Their numbers.
        perks: Vec<u32>,
    },
    /// I spectate, or no longer.
    Spectate(bool),
    /// I am away, or back.
    Afk(bool),
    /// I am ready, or not.
    Ready(bool),
    /// Send a chat message.
    Chat {
        /// The text as typed.
        text: String,
        /// To my team only (PvP).
        team: bool,
    },
    /// Start a round.
    StartRound,
    /// End the running round.
    EndRound,
    /// Join the running round.
    JoinRound,
    /// Kick a player.
    Kick {
        /// Session id.
        client: u8,
        /// Reason (may be empty).
        reason: String,
    },
    /// Ban a player.
    Ban {
        /// Session id.
        client: u8,
        /// Reason (may be empty).
        reason: String,
        /// How long; `None` = for good.
        duration: Option<BanDuration>,
    },
    /// Vote to kick a player.
    VoteKick(u8),
    /// Give a player these rights and no others.
    SetRights {
        /// Session id.
        client: u8,
        /// The bits.
        flags: u32,
        /// The console commands.
        commands: Vec<String>,
    },
    /// Turn a player's voice off or on for me.
    Mute {
        /// Session id.
        client: u8,
        /// Off.
        muted: bool,
    },
    /// Hear a player louder or quieter.
    Volume {
        /// Session id.
        client: u8,
        /// 0–2.
        volume: f32,
    },
    /// Open the server settings.
    OpenSettings,
    /// Make the server a favourite, or not.
    Favorite(bool),
    /// Stop the file transfer.
    CancelTransfer,
    /// Begin a campaign with the chosen submarine.
    NewCampaign {
        /// The name of its save.
        name: String,
        /// The seed of its map.
        seed: String,
        /// Its settings.
        settings: Box<CampaignSettings>,
    },
    /// Load a campaign.
    LoadCampaign {
        /// The save's path as the server has told it.
        path: String,
        /// The backup to go back to.
        backup: Option<u32>,
    },
    /// Ask for the backups of a save; show them with
    /// [`LobbyScreen::show_backups`](super::LobbyScreen::show_backups).
    RequestBackups(String),
    /// Leave the campaign, or end its round.
    QuitCampaign,
    /// Leave the server (the player has confirmed it).
    Leave,
}
