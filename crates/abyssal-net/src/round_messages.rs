// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The messages that start and end a round: `QueryStartgame`, `ResponseStartgame`, `Startgame`,
//! `Startgamefinalize` and `Endgame`.
//!
//! Rules: `docs/specs/net-round-start.md`. Every `write`/`read` here covers the message **body**; the
//! packet-header byte in front of it belongs to the session. Mission data inside the finalize body
//! depends on the mission classes, so [`RoundFinalize`] keeps it as the opaque rest of the message.

use abyssal_world::level::{CheckStage, CheckValues};
use abyssal_world::round::exchange::Exchange;

use crate::bitstream::{BitReader, BitWriter};
use crate::duel::LobbyRules;
use crate::error::{NetError, NetResult};
use crate::netstruct::{NetRead, NetSerialize, NetWrite, from_reader, to_bytes};

/// The mode identifier whose `Startgame` carries the campaign block.
pub const MULTIPLAYER_CAMPAIGN: &str = "multiplayercampaign";

/// How many campaign update ids `QueryStartgame` carries (one per flag, spec §2.1).
pub const CAMPAIGN_FLAG_COUNT: usize = 10;

/// How many level check values the finalize body carries (spec §4.1).
pub const LEVEL_CHECK_COUNT: usize = 19;

/// The array bound of the character info struct.
const CHARACTER_INFO_ARRAY_MAX: i32 = 255;

/// A submarine named by file name and hash.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubRef {
    /// The submarine's name.
    pub name: String,
    /// The submarine file's MD5 hash string.
    pub hash: String,
}

impl SubRef {
    fn write(&self, w: &mut BitWriter) {
        w.write_string(&self.name);
        w.write_string(&self.hash);
    }

    fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            name: r.read_string()?,
            hash: r.read_string()?,
        })
    }

    fn write_option(sub: Option<&Self>, w: &mut BitWriter) {
        w.write_bool(sub.is_some());
        if let Some(sub) = sub {
            sub.write(w);
        }
    }

    fn read_option(r: &mut BitReader) -> NetResult<Option<Self>> {
        Ok(if r.read_bool()? {
            Some(Self::read(r)?)
        } else {
            None
        })
    }
}

/// `QueryStartgame`: the server asks whether a client has what the round needs (spec §2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryStartGame {
    /// The submarine.
    pub sub: SubRef,
    /// The second team's submarine.
    pub enemy_sub: Option<SubRef>,
    /// Whether a respawn shuttle is used.
    pub using_shuttle: bool,
    /// The respawn shuttle.
    pub shuttle: SubRef,
    /// The campaign id (0 = no campaign).
    pub campaign_id: u8,
    /// The campaign's save id.
    pub campaign_save_id: u16,
    /// The last update id of every campaign flag, in flag order.
    pub campaign_update_ids: [u16; CAMPAIGN_FLAG_COUNT],
}

impl QueryStartGame {
    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        self.sub.write(w);
        SubRef::write_option(self.enemy_sub.as_ref(), w);
        w.write_bool(self.using_shuttle);
        self.shuttle.write(w);
        w.write_byte(self.campaign_id);
        w.write_u16(self.campaign_save_id);
        for id in self.campaign_update_ids {
            w.write_u16(id);
        }
    }

    /// Reads the body.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let mut query = Self {
            sub: SubRef::read(r)?,
            enemy_sub: SubRef::read_option(r)?,
            using_shuttle: r.read_bool()?,
            shuttle: SubRef::read(r)?,
            campaign_id: r.read_byte()?,
            campaign_save_id: r.read_u16()?,
            campaign_update_ids: [0; CAMPAIGN_FLAG_COUNT],
        };
        for id in &mut query.campaign_update_ids {
            *id = r.read_u16()?;
        }
        Ok(query)
    }
}

/// A preferred job and its outfit variant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobPreference {
    /// The job identifier.
    pub job: String,
    /// The variant index.
    pub variant: u8,
}

/// The character a client wants to play (spec §6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetCharacterInfo {
    /// A new name, or empty to keep the client's name.
    pub new_name: String,
    /// The head preset's tags.
    pub head_tags: Vec<String>,
    /// Hair index.
    pub hair: u8,
    /// Beard index.
    pub beard: u8,
    /// Moustache index.
    pub moustache: u8,
    /// Face attachment index.
    pub face_attachment: u8,
    /// Skin colour.
    pub skin_color: [u8; 3],
    /// Hair colour.
    pub hair_color: [u8; 3],
    /// Facial hair colour.
    pub facial_hair_color: [u8; 3],
    /// Preferred jobs, best first.
    pub jobs: Vec<JobPreference>,
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

impl NetSerialize for NetCharacterInfo {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.new_name);
        w.write_array_len(self.head_tags.len(), CHARACTER_INFO_ARRAY_MAX);
        for tag in &self.head_tags {
            w.write_string(tag);
        }
        w.write_byte(self.hair);
        w.write_byte(self.beard);
        w.write_byte(self.moustache);
        w.write_byte(self.face_attachment);
        for [r, g, b] in [self.skin_color, self.hair_color, self.facial_hair_color] {
            w.write_color_rgb(r, g, b);
        }
        w.write_array_len(self.jobs.len(), CHARACTER_INFO_ARRAY_MAX);
        for job in &self.jobs {
            w.write_string(&job.job);
            w.write_byte(job.variant);
        }
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let new_name = r.read_string()?;
        let tag_count = r.read_array_len(CHARACTER_INFO_ARRAY_MAX)?;
        let head_tags = (0..tag_count)
            .map(|_| r.read_string())
            .collect::<NetResult<_>>()?;
        let hair = r.read_byte()?;
        let beard = r.read_byte()?;
        let moustache = r.read_byte()?;
        let face_attachment = r.read_byte()?;
        let skin_color = rgb(r.read_color_rgb()?);
        let hair_color = rgb(r.read_color_rgb()?);
        let facial_hair_color = rgb(r.read_color_rgb()?);
        let job_count = r.read_array_len(CHARACTER_INFO_ARRAY_MAX)?;
        let jobs = (0..job_count)
            .map(|_| {
                Ok(JobPreference {
                    job: r.read_string()?,
                    variant: r.read_byte()?,
                })
            })
            .collect::<NetResult<_>>()?;
        Ok(Self {
            new_name,
            head_tags,
            hair,
            beard,
            moustache,
            face_attachment,
            skin_color,
            hair_color,
            facial_hair_color,
            jobs,
        })
    }
}

/// The character info block: the body of `UpdateCharacterinfo` and the tail of `ResponseStartgame`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CharacterInfoUpdate {
    /// The client only wants to watch.
    pub spectate_only: bool,
    /// The client gave up its campaign character.
    pub campaign_character_discarded: bool,
    /// The character, if sent.
    pub info: Option<NetCharacterInfo>,
}

impl CharacterInfoUpdate {
    /// Writes the block.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_bool(self.spectate_only);
        w.write_bool(self.campaign_character_discarded);
        w.write_bool(self.info.is_some());
        w.write_pad_bits();
        if let Some(info) = &self.info {
            w.write_bytes(&to_bytes(info));
        }
    }

    /// Reads the block.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let spectate_only = r.read_bool()?;
        let campaign_character_discarded = r.read_bool()?;
        let has_info = r.read_bool()?;
        r.read_pad_bits();
        Ok(Self {
            spectate_only,
            campaign_character_discarded,
            info: if has_info {
                Some(from_reader(r)?)
            } else {
                None
            },
        })
    }
}

/// `ResponseStartgame`: a client's answer to `QueryStartgame` (spec §6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartGameResponse {
    /// The client has everything the round needs.
    pub ready: bool,
    /// The client is away from the keyboard and stays in the lobby.
    pub afk: bool,
    /// The character to play.
    pub character: CharacterInfoUpdate,
}

impl StartGameResponse {
    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_bool(self.ready);
        w.write_bool(self.afk);
        self.character.write(w);
    }

    /// Reads the body.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            ready: r.read_bool()?,
            afk: r.read_bool()?,
            character: CharacterInfoUpdate::read(r)?,
        })
    }
}

/// The server settings a round start carries (spec §3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoundSettings {
    /// Players may respawn during the round.
    pub respawn_allowed: bool,
    /// Disguises hide names.
    pub allow_disguises: bool,
    /// Wiring may be changed.
    pub allow_rewiring: bool,
    /// Bought items are delivered at once.
    pub allow_immediate_item_delivery: bool,
    /// Friendly fire hurts.
    pub allow_friendly_fire: bool,
    /// Items can be given by drag and drop.
    pub allow_drag_and_drop_give: bool,
    /// The submarine's own wires are locked.
    pub lock_all_default_wires: bool,
    /// Wifi components can be linked to the chat.
    pub allow_linking_wifi_to_chat: bool,
    /// The largest money transfer a player may ask for.
    pub maximum_money_transfer_request: i32,
    /// The respawn mode.
    pub respawn_mode: u8,
    /// A respawn shuttle is used.
    pub using_shuttle: bool,
    /// The line-of-sight mode.
    pub los_mode: u8,
    /// Which enemy health bars are shown.
    pub show_enemy_health_bars: u8,
    /// Per monster species, sorted by name: may it spawn.
    pub monsters_enabled: Vec<bool>,
}

/// A round outside a campaign (spec §3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SingleRound {
    /// The level seed text.
    pub level_seed: String,
    /// The level difficulty.
    pub difficulty: f32,
    /// The forced biome, or empty.
    pub biome: String,
    /// The submarine.
    pub sub: SubRef,
    /// The respawn shuttle.
    pub shuttle: SubRef,
    /// The second team's submarine.
    pub enemy_sub: Option<SubRef>,
    /// The missions' uint identifiers.
    pub missions: Vec<u32>,
    /// What the lobby's settings say of the round; not in the message, everybody knows them.
    pub rules: LobbyRules,
}

/// A round of the multiplayer campaign (spec §3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CampaignRoundStart {
    /// The campaign id.
    pub campaign_id: u8,
    /// The round id.
    pub round_id: u8,
    /// The save the client must have.
    pub save_id: u16,
    /// The location whose level is played, or -1.
    pub next_location: i32,
    /// The connection whose level is played, or -1.
    pub next_connection: i32,
    /// The selected location, or -1.
    pub selected_location: i32,
    /// The level is mirrored.
    pub mirror_level: bool,
}

/// What a round is built from.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one per round start, never kept in numbers"
)]
pub enum RoundSource {
    /// A lobby round.
    Single(SingleRound),
    /// A campaign round.
    Campaign(CampaignRoundStart),
}

/// `Startgame`: everything a client needs to build the same round (spec §3).
#[derive(Debug, Clone, PartialEq)]
pub struct StartGame {
    /// The seed of the synced random stream.
    pub seed: i32,
    /// The game mode identifier; [`MULTIPLAYER_CAMPAIGN`] goes with [`RoundSource::Campaign`].
    pub mode: String,
    /// The server settings of the round.
    pub settings: RoundSettings,
    /// What the round is built from.
    pub source: RoundSource,
    /// The finalize body, for a client that joins a running round.
    pub finalize: Option<RoundFinalize>,
    /// What the server has exchanged for perks, once a client has heard of it (`net-pvp.md` §5.1).
    /// Not in the message.
    pub exchanges: Option<Vec<Exchange>>,
}

impl StartGame {
    /// The round has missions the start message names.
    #[must_use]
    pub fn has_missions(&self) -> bool {
        matches!(&self.source, RoundSource::Single(s) if !s.missions.is_empty())
    }

    /// A client needs the finalize message before it builds the round: only that tells which
    /// missions a campaign's round has and in what order.
    #[must_use]
    pub fn needs_finalize(&self) -> bool {
        self.has_missions() || matches!(self.source, RoundSource::Campaign(_))
    }

    /// The number of the round, 0 outside a campaign.
    #[must_use]
    pub fn round_number(&self) -> u8 {
        match &self.source {
            RoundSource::Single(_) => 0,
            RoundSource::Campaign(c) => c.round_id,
        }
    }

    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        let s = &self.settings;
        w.write_i32(self.seed);
        w.write_string(&self.mode);
        for flag in [
            s.respawn_allowed,
            s.allow_disguises,
            s.allow_rewiring,
            s.allow_immediate_item_delivery,
            s.allow_friendly_fire,
            s.allow_drag_and_drop_give,
            s.lock_all_default_wires,
            s.allow_linking_wifi_to_chat,
        ] {
            w.write_bool(flag);
        }
        w.write_i32(s.maximum_money_transfer_request);
        w.write_byte(s.respawn_mode);
        w.write_bool(s.using_shuttle);
        w.write_byte(s.los_mode);
        w.write_byte(s.show_enemy_health_bars);
        w.write_bool(self.finalize.is_some());
        w.write_pad_bits();
        w.write_var_u32(s.monsters_enabled.len() as u32);
        for &enabled in &s.monsters_enabled {
            w.write_bool(enabled);
        }
        w.write_pad_bits();
        match &self.source {
            RoundSource::Single(round) => {
                w.write_string(&round.level_seed);
                w.write_f32(round.difficulty);
                w.write_string(&round.biome);
                round.sub.write(w);
                round.shuttle.write(w);
                SubRef::write_option(round.enemy_sub.as_ref(), w);
                let count = round.missions.len().min(usize::from(u8::MAX));
                w.write_byte(count as u8);
                for &mission in &round.missions[..count] {
                    w.write_u32(mission);
                }
            }
            RoundSource::Campaign(round) => {
                w.write_byte(round.campaign_id);
                w.write_byte(round.round_id);
                w.write_u16(round.save_id);
                w.write_i32(round.next_location);
                w.write_i32(round.next_connection);
                w.write_i32(round.selected_location);
                w.write_bool(round.mirror_level);
            }
        }
        if let Some(finalize) = &self.finalize {
            finalize.write(w);
        }
    }

    /// Reads the body.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let seed = r.read_i32()?;
        let mode = r.read_string()?;
        let mut settings = RoundSettings {
            respawn_allowed: r.read_bool()?,
            allow_disguises: r.read_bool()?,
            allow_rewiring: r.read_bool()?,
            allow_immediate_item_delivery: r.read_bool()?,
            allow_friendly_fire: r.read_bool()?,
            allow_drag_and_drop_give: r.read_bool()?,
            lock_all_default_wires: r.read_bool()?,
            allow_linking_wifi_to_chat: r.read_bool()?,
            maximum_money_transfer_request: r.read_i32()?,
            respawn_mode: r.read_byte()?,
            using_shuttle: r.read_bool()?,
            los_mode: r.read_byte()?,
            show_enemy_health_bars: r.read_byte()?,
            monsters_enabled: Vec::new(),
        };
        let includes_finalize = r.read_bool()?;
        r.read_pad_bits();
        let monsters = r.read_var_u32() as usize;
        if monsters > r.bits_remaining() {
            return Err(NetError::Malformed(format!(
                "{monsters} monster flags in a message with {} bits left",
                r.bits_remaining()
            )));
        }
        settings.monsters_enabled = (0..monsters)
            .map(|_| r.read_bool())
            .collect::<NetResult<_>>()?;
        r.read_pad_bits();
        let source = if mode.eq_ignore_ascii_case(MULTIPLAYER_CAMPAIGN) {
            RoundSource::Campaign(CampaignRoundStart {
                campaign_id: r.read_byte()?,
                round_id: r.read_byte()?,
                save_id: r.read_u16()?,
                next_location: r.read_i32()?,
                next_connection: r.read_i32()?,
                selected_location: r.read_i32()?,
                mirror_level: r.read_bool()?,
            })
        } else {
            let mut round = SingleRound {
                level_seed: r.read_string()?,
                difficulty: r.read_f32()?,
                biome: r.read_string()?,
                sub: SubRef::read(r)?,
                shuttle: SubRef::read(r)?,
                enemy_sub: SubRef::read_option(r)?,
                missions: Vec::new(),
                rules: LobbyRules::default(),
            };
            let count = r.read_byte()?;
            round.missions = (0..count).map(|_| r.read_u32()).collect::<NetResult<_>>()?;
            RoundSource::Single(round)
        };
        Ok(Self {
            seed,
            mode,
            settings,
            source,
            finalize: if includes_finalize {
                Some(RoundFinalize::read(r)?)
            } else {
                None
            },
            exchanges: None,
        })
    }
}

/// `Startgamefinalize`: the server's proof of what it built (spec §4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoundFinalize {
    /// Content files the client should load ahead of time.
    pub preload: Vec<String>,
    /// The campaign round id (0 outside a campaign).
    pub round_id: u8,
    /// The submarine file's check value.
    pub sub_check: i32,
    /// The mission identifiers in the server's order.
    pub missions: Vec<String>,
    /// The level check values in wire order (spec §4.1).
    pub level_checks: [i32; LEVEL_CHECK_COUNT],
    /// The rest: initial mission data, active orders, disembark perks. Its layout depends on the
    /// mission classes, see [`RoundFinalize::plain_tail`].
    pub tail: Vec<u8>,
}

/// The level's check values in wire order (spec §4.1): the outposts come before the floating ice
/// there, although they are generated after the ice spires.
#[must_use]
pub fn level_checks_in_wire_order(checks: &CheckValues) -> [i32; LEVEL_CHECK_COUNT] {
    use CheckStage as S;
    [
        S::LevelGenParams,
        S::Size,
        S::GenStart,
        S::TunnelGen1,
        S::TunnelGen2,
        S::AbyssGen,
        S::CaveGen,
        S::VoronoiGen,
        S::VoronoiGen2,
        S::VoronoiGen3,
        S::Ruins,
        S::Outposts,
        S::FloatingIce,
        S::LevelBodies,
        S::IceSpires,
        S::TopAndBottom,
        S::PlaceLevelObjects,
        S::GenerateItems,
        S::Finish,
    ]
    .map(|stage| checks.get(stage))
}

/// The rest of a finalize body in a round without missions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlainTail {
    /// The number of active orders, if the round has a crew manager.
    pub active_orders: Option<u16>,
    /// The client applies the disembark perks.
    pub apply_perks: bool,
}

impl RoundFinalize {
    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.preload.len() as u16);
        for path in &self.preload {
            w.write_string(path);
        }
        w.write_byte(self.round_id);
        w.write_i32(self.sub_check);
        w.write_byte(self.missions.len() as u8);
        for mission in &self.missions {
            w.write_string(mission);
        }
        for check in self.level_checks {
            w.write_i32(check);
        }
        w.write_bytes(&self.tail);
    }

    /// Reads the body to the end of the message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let preload_count = r.read_u16()?;
        let preload = (0..preload_count)
            .map(|_| r.read_string())
            .collect::<NetResult<_>>()?;
        let round_id = r.read_byte()?;
        let sub_check = r.read_i32()?;
        let mission_count = r.read_byte()?;
        let missions = (0..mission_count)
            .map(|_| r.read_string())
            .collect::<NetResult<_>>()?;
        let mut level_checks = [0; LEVEL_CHECK_COUNT];
        for check in &mut level_checks {
            *check = r.read_i32()?;
        }
        // The body may start inside a byte (behind a campaign `Startgame`), so the tail keeps its
        // own bit alignment: whole bytes from here, the last one zero-filled.
        let bits = r.bits_remaining();
        let mut tail = Vec::with_capacity(bits.div_ceil(8));
        let mut left = bits;
        while left > 0 {
            let n = left.min(8);
            tail.push(r.read_bits(n as u32)? as u8);
            left -= n;
        }
        Ok(Self {
            preload,
            round_id,
            sub_check,
            missions,
            level_checks,
            tail,
        })
    }

    /// Sets the rest of the body for a round without missions and without active orders.
    #[must_use]
    pub fn with_plain_tail(mut self, tail: PlainTail) -> Self {
        let mut w = BitWriter::new();
        w.write_bool(tail.active_orders.is_some());
        if tail.active_orders.is_some() {
            w.write_u16(0);
        }
        w.write_bool(tail.apply_perks);
        self.tail = w.finish();
        self
    }

    /// Reads the rest of the body in a round without missions; `None` if there are missions or
    /// active orders in it.
    pub fn plain_tail(&self) -> NetResult<Option<PlainTail>> {
        if !self.missions.is_empty() {
            return Ok(None);
        }
        let mut r = BitReader::new(&self.tail);
        let active_orders = if r.read_bool()? {
            Some(r.read_u16()?)
        } else {
            None
        };
        if active_orders.is_some_and(|n| n > 0) {
            return Ok(None);
        }
        Ok(Some(PlainTail {
            active_orders,
            apply_perks: r.read_bool()?,
        }))
    }
}

/// How a mission ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MissionResult {
    /// The mission succeeded.
    pub completed: bool,
    /// The mission failed.
    pub failed: bool,
    /// Why the outpost was destroyed, if it was.
    pub outpost_destroyed_reason: u8,
}

/// How a traitor event ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraitorResults {
    /// The session id of the client voted as the traitor (0 = nobody).
    pub voted_session_id: u8,
    /// The vote found the traitor.
    pub voted_correctly: bool,
    /// The traitor reached the objective.
    pub objective_successful: bool,
    /// What the traitor pays.
    pub money_penalty: i32,
    /// The traitor event.
    pub event: String,
}

impl NetSerialize for TraitorResults {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_byte(self.voted_session_id);
        w.write_bool(self.voted_correctly);
        w.write_bool(self.objective_successful);
        w.write_i32(self.money_penalty);
        w.write_string(&self.event);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            voted_session_id: r.read_byte()?,
            voted_correctly: r.read_bool()?,
            objective_successful: r.read_bool()?,
            money_penalty: r.read_i32()?,
            event: r.read_string()?,
        })
    }
}

/// `Endgame`: the round is over (spec §5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EndGame {
    /// The campaign transition.
    pub transition: u8,
    /// The campaign was saved.
    pub saved: bool,
    /// The number of world steps, or -1.
    pub world_steps: i32,
    /// The round's length in seconds.
    pub duration: f32,
    /// The end message in server-message format.
    pub message: String,
    /// Every mission's result.
    pub missions: Vec<MissionResult>,
    /// The winning team (0 = none).
    pub winning_team: u8,
    /// The traitor event's result.
    pub traitor: Option<TraitorResults>,
}

impl EndGame {
    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_byte(self.transition);
        w.write_bool(self.saved);
        w.write_i32(self.world_steps);
        w.write_f32(self.duration);
        w.write_string(&self.message);
        w.write_byte(self.missions.len() as u8);
        for mission in &self.missions {
            w.write_bool(mission.completed);
            w.write_bool(mission.failed);
            w.write_byte(mission.outpost_destroyed_reason);
        }
        w.write_byte(self.winning_team);
        w.write_bool(self.traitor.is_some());
        if let Some(traitor) = &self.traitor {
            w.write_bytes(&to_bytes(traitor));
        }
    }

    /// Reads the body.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let transition = r.read_byte()?;
        let saved = r.read_bool()?;
        let world_steps = r.read_i32()?;
        let duration = r.read_f32()?;
        let message = r.read_string()?;
        let count = r.read_byte()?;
        let missions = (0..count)
            .map(|_| {
                Ok(MissionResult {
                    completed: r.read_bool()?,
                    failed: r.read_bool()?,
                    outpost_destroyed_reason: r.read_byte()?,
                })
            })
            .collect::<NetResult<_>>()?;
        Ok(Self {
            transition,
            saved,
            world_steps,
            duration,
            message,
            missions,
            winning_team: r.read_byte()?,
            traitor: if r.read_bool()? {
                Some(from_reader(r)?)
            } else {
                None
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(name: &str) -> SubRef {
        SubRef {
            name: name.to_owned(),
            hash: format!("{name}-hash"),
        }
    }

    /// Writes, reads back, and checks equality, full consumption, equal bytes the second time, and
    /// that no truncated prefix makes the reader panic.
    fn check<T: PartialEq + std::fmt::Debug>(
        value: &T,
        write: impl Fn(&T, &mut BitWriter),
        read: impl Fn(&mut BitReader) -> NetResult<T>,
    ) {
        let mut w = BitWriter::new();
        write(value, &mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let back = read(&mut r).expect("reads back");
        assert_eq!(&back, value);
        assert!(r.bits_remaining() < 8, "{} bits left", r.bits_remaining());
        let mut again = BitWriter::new();
        write(&back, &mut again);
        assert_eq!(again.finish(), bytes);
        for len in 0..bytes.len() {
            let _ = read(&mut BitReader::new(&bytes[..len]));
        }
    }

    fn finalize() -> RoundFinalize {
        let mut level_checks = [0; LEVEL_CHECK_COUNT];
        for (i, v) in level_checks.iter_mut().enumerate() {
            *v = i as i32 * 1_000_003 - 5;
        }
        RoundFinalize {
            preload: vec!["Content/Characters/Test/Test.xml".to_owned()],
            round_id: 3,
            sub_check: -77,
            missions: Vec::new(),
            level_checks,
            tail: Vec::new(),
        }
        .with_plain_tail(PlainTail {
            active_orders: Some(0),
            apply_perks: true,
        })
    }

    fn start(source: RoundSource, mode: &str, finalize: Option<RoundFinalize>) -> StartGame {
        StartGame {
            seed: -123_456,
            mode: mode.to_owned(),
            settings: RoundSettings {
                respawn_allowed: true,
                allow_rewiring: true,
                allow_linking_wifi_to_chat: true,
                maximum_money_transfer_request: 5000,
                respawn_mode: 1,
                using_shuttle: true,
                los_mode: 2,
                show_enemy_health_bars: 1,
                monsters_enabled: vec![true, false, true, true, false, true, true, true, false],
                ..RoundSettings::default()
            },
            source,
            finalize,
            exchanges: None,
        }
    }

    #[test]
    fn query_round_trips() {
        let mut query = QueryStartGame {
            sub: sub("Boat"),
            enemy_sub: None,
            using_shuttle: true,
            shuttle: sub("Dinghy"),
            campaign_id: 2,
            campaign_save_id: 9,
            campaign_update_ids: [1, 2, 3, 4, 5, 6, 7, 8, 9, 65535],
        };
        check(&query, QueryStartGame::write, QueryStartGame::read);
        query.enemy_sub = Some(sub("Other"));
        check(&query, QueryStartGame::write, QueryStartGame::read);
    }

    #[test]
    fn response_round_trips_with_and_without_a_character() {
        let mut response = StartGameResponse {
            ready: true,
            afk: false,
            character: CharacterInfoUpdate {
                spectate_only: false,
                campaign_character_discarded: true,
                info: Some(NetCharacterInfo {
                    new_name: "Test".to_owned(),
                    head_tags: vec!["head1".to_owned(), "female".to_owned()],
                    hair: 1,
                    beard: 0,
                    moustache: 255,
                    face_attachment: 4,
                    skin_color: [1, 2, 3],
                    hair_color: [4, 5, 6],
                    facial_hair_color: [7, 8, 9],
                    jobs: vec![JobPreference {
                        job: "captain".to_owned(),
                        variant: 1,
                    }],
                }),
            },
        };
        check(&response, StartGameResponse::write, StartGameResponse::read);
        response.character.info = None;
        check(&response, StartGameResponse::write, StartGameResponse::read);
    }

    #[test]
    fn start_game_round_trips_in_both_variants() {
        let single = RoundSource::Single(SingleRound {
            level_seed: "seed".to_owned(),
            difficulty: 42.5,
            biome: String::new(),
            sub: sub("Boat"),
            shuttle: sub("Dinghy"),
            enemy_sub: Some(sub("Other")),
            missions: vec![7, 0xFFFF_FFFF],
            rules: LobbyRules::default(),
        });
        let campaign = RoundSource::Campaign(CampaignRoundStart {
            campaign_id: 1,
            round_id: 2,
            save_id: 3,
            next_location: -1,
            next_connection: 12,
            selected_location: 4,
            mirror_level: true,
        });
        for (source, mode) in [(single, "sandbox"), (campaign, MULTIPLAYER_CAMPAIGN)] {
            check(
                &start(source.clone(), mode, None),
                StartGame::write,
                StartGame::read,
            );
            // The finalize body starts one bit into a byte here, so its opaque tail may gain a
            // zero byte of padding: compare what the tail says, not its length.
            let joined = start(source, mode, Some(finalize()));
            let mut w = BitWriter::new();
            joined.write(&mut w);
            let bytes = w.finish();
            let mut back = StartGame::read(&mut BitReader::new(&bytes)).expect("reads back");
            let read = back.finalize.take().expect("finalize");
            assert_eq!(read.plain_tail(), finalize().plain_tail());
            assert_eq!(read.level_checks, finalize().level_checks);
            assert_eq!(read.preload, finalize().preload);
            assert_eq!((read.round_id, read.sub_check), (3, -77));
            assert_eq!(back.source, joined.source);
            assert_eq!(back.settings, joined.settings);
        }
    }

    #[test]
    fn a_huge_monster_count_is_an_error() {
        let mut w = BitWriter::new();
        w.write_i32(0);
        w.write_string("sandbox");
        w.write_byte(0);
        w.write_i32(0);
        w.write_byte(0);
        w.write_bool(false);
        w.write_byte(0);
        w.write_byte(0);
        w.write_bool(false);
        w.write_pad_bits();
        w.write_var_u32(u32::MAX);
        let bytes = w.finish();
        assert!(StartGame::read(&mut BitReader::new(&bytes)).is_err());
    }

    #[test]
    fn finalize_round_trips_and_knows_its_plain_tail() {
        let mut body = finalize();
        check(&body, RoundFinalize::write, RoundFinalize::read);
        assert!(body.plain_tail().expect("reads").is_some());
        body.missions = vec!["salvage".to_owned()];
        assert_eq!(body.plain_tail(), Ok(None));
    }

    #[test]
    fn end_game_round_trips() {
        let mut end = EndGame {
            transition: 3,
            saved: true,
            world_steps: -1,
            duration: 612.25,
            message: "RoundSummaryRoundHasEnded".to_owned(),
            missions: vec![
                MissionResult {
                    completed: true,
                    ..MissionResult::default()
                },
                MissionResult {
                    failed: true,
                    outpost_destroyed_reason: 2,
                    ..MissionResult::default()
                },
            ],
            winning_team: 1,
            traitor: None,
        };
        check(&end, EndGame::write, EndGame::read);
        end.traitor = Some(TraitorResults {
            voted_session_id: 4,
            voted_correctly: true,
            objective_successful: false,
            money_penalty: 100,
            event: "sabotage".to_owned(),
        });
        check(&end, EndGame::write, EndGame::read);
    }
}
