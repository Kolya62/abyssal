// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character event bodies, server to client, and the two blocks they share with spawn records and
//! position updates: the health status and the character info.
//!
//! Rules: `docs/specs/net-entity-events.md` §5, §11, §12.

use crate::bitstream::{BitReader, BitWriter};
use crate::client_list::CharacterTeamType;
use crate::codec::{
    Codec, Fraction, Int, ReadCodec, Wire, WriteCodec, list_u8, list_u16, wire_struct,
};
use crate::error::{NetError, NetResult};
use crate::item_events::{InventorySlots, rest};
use crate::netstruct::{NetEnum, NetRead, NetSerialize, NetWrite, from_bytes, to_bytes};

/// The last character event type (5 bits).
pub(crate) const LAST_EVENT_TYPE: i32 = 18;
/// The last cause of death.
const LAST_CAUSE: i32 = 6;
/// The cause "affliction", which names the affliction.
const CAUSE_AFFLICTION: i32 = 4;

/// An affliction. Its strength and timers are fractions of the prefab's bounds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AfflictionState {
    /// The prefab's uint identifier.
    pub prefab: u32,
    /// Strength, as a fraction of the maximum.
    pub strength: Fraction,
    /// The timers of its periodic effects, as fractions of their ranges.
    pub timers: Vec<Fraction>,
}

impl Wire for AfflictionState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u32(&mut self.prefab)?;
        self.strength.code(c)?;
        list_u8(&mut self.timers, 8, c)
    }
}

/// A character's afflictions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HealthState {
    /// Afflictions of the whole body.
    pub body: Vec<AfflictionState>,
    /// Afflictions of limbs, each with the index of the limb's health.
    pub limbs: Vec<(i32, AfflictionState)>,
}

impl HealthState {
    /// `limb_healths` is the number of limb healths of the species.
    fn code<C: Codec>(&mut self, limb_healths: i32, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.body, 48, c)?;
        let mut count = self.limbs.len().min(255) as u8;
        c.u8(&mut count)?;
        if C::READING {
            self.limbs = vec![(0, AfflictionState::default()); usize::from(count)];
        }
        for (limb, affliction) in self.limbs.iter_mut().take(usize::from(count)) {
            c.ranged_i32(limb, 0, limb_healths.max(1) - 1)?;
            affliction.code(c)?;
        }
        Ok(())
    }
}

/// How a character died.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Death {
    /// The cause (0 unknown … 4 affliction, 5 disconnected).
    pub cause: i32,
    /// The affliction (uint identifier) if that was the cause.
    pub affliction: u32,
    /// The killer (0 = none).
    pub killer: u16,
    /// The afflictions, if they were sent along.
    pub health: Option<HealthState>,
}

/// Which joints and limbs are severed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Severed {
    /// No blood and no sound for it.
    pub no_effects: bool,
    /// Joint indices.
    pub joints: Vec<u8>,
    /// Limb indices.
    pub limbs: Vec<u8>,
}

/// The health status block (§11).
#[derive(Debug, Clone, PartialEq)]
pub struct StatusState {
    /// Alive with these afflictions, or dead.
    pub life: Life,
    /// Severed limbs, if sent.
    pub severed: Option<Severed>,
}

/// Alive or dead.
#[derive(Debug, Clone, PartialEq)]
pub enum Life {
    /// Alive.
    Alive(HealthState),
    /// Dead.
    Dead(Death),
}

impl Default for StatusState {
    fn default() -> Self {
        Self {
            life: Life::Alive(HealthState::default()),
            severed: None,
        }
    }
}

impl StatusState {
    /// Codes the block; `limb_healths` as in [`CharacterLayout`].
    pub(crate) fn code<C: Codec>(&mut self, limb_healths: i32, c: &mut C) -> NetResult<()> {
        let mut dead = matches!(self.life, Life::Dead(_));
        c.bool(&mut dead)?;
        if C::READING && dead {
            self.life = Life::Dead(Death::default());
        }
        match &mut self.life {
            Life::Alive(health) => health.code(limb_healths, c)?,
            Life::Dead(death) => {
                c.ranged_i32(&mut death.cause, 0, LAST_CAUSE)?;
                if death.cause == CAUSE_AFFLICTION {
                    c.u32(&mut death.affliction)?;
                }
                c.u16(&mut death.killer)?;
                let mut has_health = death.health.is_some();
                c.bool(&mut has_health)?;
                if C::READING {
                    death.health = has_health.then(HealthState::default);
                }
                if let Some(health) = &mut death.health {
                    health.code(limb_healths, c)?;
                }
            }
        }
        let mut has_severed = self.severed.is_some();
        c.bool(&mut has_severed)?;
        if C::READING {
            self.severed = has_severed.then(Severed::default);
        }
        if let Some(s) = &mut self.severed {
            c.bool(&mut s.no_effects)?;
            list_u8(&mut s.joints, 8, c)?;
            list_u8(&mut s.limbs, 8, c)?;
        }
        Ok(())
    }

    /// Reads the block.
    pub fn read(limb_healths: i32, r: &mut BitReader) -> NetResult<Self> {
        let mut status = Self::default();
        status.code(limb_healths, &mut ReadCodec(r))?;
        Ok(status)
    }

    /// Writes the block.
    pub fn write(&self, limb_healths: i32, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(limb_healths, &mut WriteCodec(w))
    }
}

wire_struct! {
    /// A skill and its level.
    pub struct SkillState {
        /// The skill.
        pub skill: String,
        /// Its level.
        pub level: f32,
    }
}

/// A character's job.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobState {
    /// The prefab's uint identifier.
    pub job: u32,
    /// The outfit variant.
    pub variant: u8,
    /// The skills, sorted by identifier.
    pub skills: Vec<SkillState>,
}

/// The character info block (§12).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterInfoState {
    /// The info's id.
    pub id: u16,
    /// Name.
    pub name: String,
    /// The original name, if it was changed.
    pub original_name: Option<String>,
    /// The player may rename the character.
    pub renaming: bool,
    /// The bot status.
    pub bot_status: u8,
    /// Salary.
    pub salary: i32,
    /// The head preset's tags.
    pub head_tags: Vec<String>,
    /// Hair, beard, moustache and face attachment.
    pub attachments: [u8; 4],
    /// Skin, hair and facial hair colour.
    pub colors: [[u8; 3]; 3],
    /// The NPC set, if it is an NPC of one.
    pub npc_set: String,
    /// The NPC prefab.
    pub npc: String,
    /// The faction whose reputation hiring needs, and how much.
    pub hire_reputation: Option<(String, f32)>,
    /// The job.
    pub job: Option<JobState>,
    /// Experience points.
    pub experience: i32,
    /// Extra talent points.
    pub talent_points: Int<0, 100>,
    /// Dead for good.
    pub permanently_dead: bool,
    /// Talent points that can be refunded.
    pub refund_points: Int<0, 100>,
    /// How often the talents were reset.
    pub reset_count: Int<0, 100>,
}

impl Wire for CharacterInfoState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u16(&mut self.id)?;
        c.string(&mut self.name)?;
        self.original_name.code(c)?;
        c.bool(&mut self.renaming)?;
        c.u8(&mut self.bot_status)?;
        c.i32(&mut self.salary)?;
        list_u8(&mut self.head_tags, 8, c)?;
        self.attachments.code(c)?;
        self.colors.code(c)?;
        c.string(&mut self.npc_set)?;
        c.string(&mut self.npc)?;
        // No flag: an empty faction means there is no reputation behind it.
        let (mut faction, mut reputation) = self.hire_reputation.take().unwrap_or_default();
        c.string(&mut faction)?;
        if !faction.is_empty() {
            c.f32(&mut reputation)?;
            self.hire_reputation = Some((faction, reputation));
        }
        // No flag either: job 0 means none, and is still followed by one (zero) byte.
        let mut job = self.job.take().unwrap_or_default();
        c.u32(&mut job.job)?;
        c.u8(&mut job.variant)?;
        if job.job != 0 {
            list_u8(&mut job.skills, 40, c)?;
            self.job = Some(job);
        }
        c.i32(&mut self.experience)?;
        self.talent_points.code(c)?;
        c.bool(&mut self.permanently_dead)?;
        self.refund_points.code(c)?;
        self.reset_count.code(c)
    }
}

wire_struct! {
    /// An attack.
    pub struct AttackState {
        /// The attacking limb (255 = none).
        pub limb: u8,
        /// The target (0 = none).
        pub target: u16,
        /// The target's limb (255 = none).
        pub target_limb: u8,
        /// Where the attacker is (sim units).
        pub position: [f32; 2],
    }
}

/// What a bot is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum BotObjective {
    /// Nothing is known.
    None,
    /// It follows an order; the raw rest holds the order's uint identifier and its option.
    Order(Option<Vec<u8>>),
    /// It pursues an objective.
    Objective(Option<ObjectiveState>),
}

wire_struct! {
    /// A bot's own objective.
    pub struct ObjectiveState {
        /// The objective.
        pub identifier: String,
        /// Its option.
        pub option: String,
        /// The item it operates (0 = none).
        pub target: u16,
    }
}

wire_struct! {
    /// A character latched onto something.
    pub struct Latch {
        /// The character's position (sim units).
        pub position: [f32; 2],
        /// The surface's normal.
        pub normal: [f32; 2],
        /// Where it holds on.
        pub attach_position: [f32; 2],
        /// The level wall, -1 = none.
        pub level_wall: i32,
        /// The wall or character (0 = none).
        pub target: u16,
    }
}

wire_struct! {
    /// A talent.
    pub struct TalentState {
        /// Unlocked in this round.
        pub added_this_round: bool,
        /// The prefab's uint identifier.
        pub talent: u32,
    }
}

wire_struct! {
    /// A permanent stat.
    pub struct PermanentStat {
        /// What it is for.
        pub identifier: String,
        /// Its value.
        pub value: f32,
        /// Lost on death.
        pub remove_on_death: bool,
    }
}

/// Items that belong to another team from now on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemTeamChange {
    /// The team.
    pub team: u8,
    /// The items.
    pub items: Vec<u16>,
}

/// The most items of an [`ItemTeamChange`].
const MAX_TEAM_ITEMS: u16 = u16::MAX;

impl NetSerialize for ItemTeamChange {
    fn net_write(&self, w: &mut NetWrite) {
        let team = CharacterTeamType::from_i32(i32::from(self.team)).unwrap_or_default();
        w.write_enum(team);
        let items = &self.items[..self.items.len().min(usize::from(MAX_TEAM_ITEMS))];
        w.write_array_len(items.len(), i32::from(MAX_TEAM_ITEMS));
        for &item in items {
            w.write_u16(item);
        }
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let team: CharacterTeamType = r.read_enum()?;
        let count = r.read_array_len(i32::from(MAX_TEAM_ITEMS))?;
        Ok(Self {
            team: u8::try_from(team.to_i32()).unwrap_or(0),
            items: (0..count).map(|_| r.read_u16()).collect::<NetResult<_>>()?,
        })
    }
}

impl ItemTeamChange {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut bytes = if C::READING {
            Vec::new()
        } else {
            to_bytes(self)
        };
        rest(&mut bytes, c)?;
        if C::READING {
            *self = from_bytes(&bytes)?;
        }
        Ok(())
    }
}

/// A character event (§5).
#[derive(Debug, Clone, PartialEq)]
pub enum CharacterEvent {
    /// The contents of the inventory.
    Inventory {
        /// The newest event when this was written (see [`crate::item_events::ItemEvent`]).
        after_event: u16,
        /// The slots.
        slots: InventorySlots,
    },
    /// Who controls the character.
    Control {
        /// The receiving client does.
        is_you: bool,
        /// The controlling client's session id (0 = nobody).
        owner: u8,
        /// The character that client controlled before (0 = none).
        previous: u16,
        /// It may be renamed.
        renaming: bool,
    },
    /// Health.
    Status {
        /// The health status.
        status: StatusState,
        /// Cannot be hurt.
        god_mode: bool,
    },
    /// An AI picked a target.
    SetAttackTarget(AttackState),
    /// An attack hits now.
    ExecuteAttack(AttackState),
    /// The campaign interaction offered.
    CampaignInteraction {
        /// The interaction; [`INTERACTION_STORE`] carries a merchant.
        interaction: u8,
        /// Only while conscious.
        needs_consciousness: bool,
        /// The merchant of a store.
        merchant: Option<String>,
    },
    /// What a bot is doing.
    Objective(BotObjective),
    /// The team changed.
    Team(u8),
    /// Joined the crew, with these belongings.
    AddToCrew(ItemTeamChange),
    /// Left the crew, with these belongings.
    RemoveFromCrew(ItemTeamChange),
    /// Experience.
    Experience {
        /// Points.
        points: i32,
        /// Extra talent points.
        talent_points: i32,
    },
    /// All talents.
    Talents(Vec<TalentState>),
    /// A skill changed; an empty skill: the character has no job.
    Skill {
        /// The skill.
        skill: String,
        /// Show the change even if it is small, and the new level.
        change: Option<(bool, f32)>,
    },
    /// Money.
    Money(i32),
    /// The permanent stats of one type.
    PermanentStats {
        /// The stat type.
        stat: u8,
        /// Its values.
        values: Vec<PermanentStat>,
    },
    /// Latched onto a target, or let go.
    Latch(Option<Latch>),
    /// Refundable talent points.
    RefundPoints(i32),
    /// The refund was made.
    ConfirmRefund,
}

/// What reading a character's events needs to know about its species.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterLayout {
    /// The number of limb healths (`<LimbHealth>` elements).
    pub limb_healths: i32,
}

/// The campaign interaction of a store.
pub const INTERACTION_STORE: u8 = 5;

impl CharacterEvent {
    /// The wire number of the event type.
    #[must_use]
    pub fn event_type(&self) -> i32 {
        match self {
            Self::Inventory { .. } => 0,
            Self::Control { .. } => 1,
            Self::Status { .. } => 2,
            Self::SetAttackTarget(_) => 4,
            Self::ExecuteAttack(_) => 5,
            Self::CampaignInteraction { .. } => 6,
            Self::Objective(_) => 7,
            Self::Team(_) => 8,
            Self::AddToCrew(_) => 9,
            Self::Experience { .. } => 10,
            Self::Talents(_) => 11,
            Self::Skill { .. } => 12,
            Self::Money(_) => 13,
            Self::PermanentStats { .. } => 14,
            Self::RemoveFromCrew(_) => 15,
            Self::Latch(_) => 16,
            Self::RefundPoints(_) => 17,
            Self::ConfirmRefund => 18,
        }
    }

    fn blank(event_type: i32) -> NetResult<Self> {
        Ok(match event_type {
            0 => Self::Inventory {
                after_event: 0,
                slots: InventorySlots::default(),
            },
            1 => Self::Control {
                is_you: false,
                owner: 0,
                previous: 0,
                renaming: false,
            },
            2 => Self::Status {
                status: StatusState::default(),
                god_mode: false,
            },
            4 => Self::SetAttackTarget(AttackState::default()),
            5 => Self::ExecuteAttack(AttackState::default()),
            6 => Self::CampaignInteraction {
                interaction: 0,
                needs_consciousness: false,
                merchant: None,
            },
            7 => Self::Objective(BotObjective::None),
            8 => Self::Team(0),
            9 => Self::AddToCrew(ItemTeamChange::default()),
            10 => Self::Experience {
                points: 0,
                talent_points: 0,
            },
            11 => Self::Talents(Vec::new()),
            12 => Self::Skill {
                skill: String::new(),
                change: None,
            },
            13 => Self::Money(0),
            14 => Self::PermanentStats {
                stat: 0,
                values: Vec::new(),
            },
            15 => Self::RemoveFromCrew(ItemTeamChange::default()),
            16 => Self::Latch(None),
            17 => Self::RefundPoints(0),
            18 => Self::ConfirmRefund,
            n => {
                return Err(NetError::Malformed(format!(
                    "a server does not send character events of type {n}"
                )));
            }
        })
    }

    fn code<C: Codec>(&mut self, layout: CharacterLayout, c: &mut C) -> NetResult<()> {
        let mut event_type = self.event_type();
        c.ranged_i32(&mut event_type, 0, LAST_EVENT_TYPE)?;
        if C::READING {
            *self = Self::blank(event_type)?;
        }
        match self {
            Self::Inventory { after_event, slots } => {
                c.u16(after_event)?;
                slots.code(c)
            }
            Self::Control {
                is_you,
                owner,
                previous,
                renaming,
            } => {
                c.bool(is_you)?;
                c.u8(owner)?;
                c.u16(previous)?;
                c.bool(renaming)
            }
            Self::Status { status, god_mode } => {
                status.code(layout.limb_healths, c)?;
                c.bool(god_mode)
            }
            Self::SetAttackTarget(a) | Self::ExecuteAttack(a) => a.code(c),
            Self::CampaignInteraction {
                interaction,
                needs_consciousness,
                merchant,
            } => {
                c.u8(interaction)?;
                c.bool(needs_consciousness)?;
                if *interaction == INTERACTION_STORE {
                    c.string(merchant.get_or_insert_default())
                } else {
                    Ok(())
                }
            }
            Self::Objective(objective) => objective.code(c),
            Self::Team(team) => c.u8(team),
            Self::AddToCrew(change) | Self::RemoveFromCrew(change) => change.code(c),
            Self::Experience {
                points,
                talent_points,
            } => {
                c.i32(points)?;
                c.i32(talent_points)
            }
            Self::Talents(talents) => list_u16(talents, 33, c),
            Self::Skill { skill, change } => {
                c.string(skill)?;
                if skill.is_empty() {
                    *change = None;
                    return Ok(());
                }
                let (notify, level) = change.get_or_insert((false, 0.0));
                c.bool(notify)?;
                c.f32(level)
            }
            Self::Money(v) | Self::RefundPoints(v) => c.i32(v),
            Self::PermanentStats { stat, values } => {
                let mut count = values.len().min(255) as u8;
                c.u8(&mut count)?;
                c.u8(stat)?;
                crate::codec::list(values, usize::from(count), 41, c)
            }
            Self::Latch(latch) => latch.code(c),
            Self::ConfirmRefund => Ok(()),
        }
    }

    /// Reads an event body.
    pub fn read(layout: CharacterLayout, r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::ConfirmRefund;
        event.code(layout, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event body.
    pub fn write(&self, layout: CharacterLayout, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(layout, &mut WriteCodec(w))
    }
}

impl BotObjective {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut kind = match self {
            Self::None => 0,
            Self::Order(_) => 1,
            Self::Objective(_) => 2,
        };
        c.ranged_i32(&mut kind, 0, 2)?;
        let mut valid = match self {
            Self::None => false,
            Self::Order(o) => o.is_some(),
            Self::Objective(o) => o.is_some(),
        };
        // Matches original behaviour: a bot without any objective type sends nothing more, but a
        // character that is no bot sends a "not valid" flag for every type.
        if kind != 0 || (C::READING && c.bits_left() > 0) {
            c.bool(&mut valid)?;
        }
        if C::READING {
            *self = match kind {
                1 => Self::Order(valid.then(Vec::new)),
                2 => Self::Objective(valid.then(ObjectiveState::default)),
                _ => Self::None,
            };
        }
        match self {
            Self::Order(Some(bytes)) => rest(bytes, c),
            Self::Objective(Some(o)) => o.code(c),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{read_wire, write_wire};

    const HUMAN: CharacterLayout = CharacterLayout { limb_healths: 6 };

    fn health() -> HealthState {
        let affliction = |prefab| AfflictionState {
            prefab,
            strength: crate::codec::Quant(1.0),
            timers: vec![crate::codec::Quant(0.0)],
        };
        HealthState {
            body: vec![affliction(1), affliction(2)],
            limbs: vec![(5, affliction(3))],
        }
    }

    #[test]
    fn character_events_round_trip() {
        let events = [
            CharacterEvent::Inventory {
                after_event: 4,
                slots: InventorySlots::default(),
            },
            CharacterEvent::Control {
                is_you: true,
                owner: 2,
                previous: 77,
                renaming: false,
            },
            CharacterEvent::Status {
                status: StatusState {
                    life: Life::Alive(health()),
                    severed: Some(Severed {
                        no_effects: true,
                        joints: vec![1, 2],
                        limbs: vec![3],
                    }),
                },
                god_mode: true,
            },
            CharacterEvent::Status {
                status: StatusState {
                    life: Life::Dead(Death {
                        cause: CAUSE_AFFLICTION,
                        affliction: 9,
                        killer: 10,
                        health: Some(health()),
                    }),
                    severed: None,
                },
                god_mode: false,
            },
            CharacterEvent::ExecuteAttack(AttackState::default()),
            CharacterEvent::AddToCrew(ItemTeamChange {
                team: 1,
                items: vec![5, 700],
            }),
            CharacterEvent::RemoveFromCrew(ItemTeamChange::default()),
            CharacterEvent::CampaignInteraction {
                interaction: INTERACTION_STORE,
                needs_consciousness: true,
                merchant: Some("merchant".to_owned()),
            },
            CharacterEvent::CampaignInteraction {
                interaction: 1,
                needs_consciousness: false,
                merchant: None,
            },
            CharacterEvent::Objective(BotObjective::Objective(Some(ObjectiveState {
                identifier: "fix".to_owned(),
                option: String::new(),
                target: 3,
            }))),
            CharacterEvent::Objective(BotObjective::Order(None)),
            CharacterEvent::Team(2),
            CharacterEvent::Experience {
                points: 100,
                talent_points: 1,
            },
            CharacterEvent::Talents(vec![TalentState {
                added_this_round: true,
                talent: 5,
            }]),
            CharacterEvent::Skill {
                skill: "helm".to_owned(),
                change: Some((true, 40.0)),
            },
            CharacterEvent::Skill {
                skill: String::new(),
                change: None,
            },
            CharacterEvent::Money(-5),
            CharacterEvent::PermanentStats {
                stat: 3,
                values: vec![PermanentStat::default()],
            },
            CharacterEvent::Latch(Some(Latch::default())),
            CharacterEvent::Latch(None),
            CharacterEvent::RefundPoints(2),
            CharacterEvent::ConfirmRefund,
        ];
        for event in events {
            let mut w = BitWriter::new();
            event.write(HUMAN, &mut w).expect("writes");
            let bits = w.len_bits();
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            assert_eq!(CharacterEvent::read(HUMAN, &mut r), Ok(event.clone()));
            assert_eq!(r.bit_position(), bits, "{event:?}");
            for len in 0..bytes.len() {
                let _ = CharacterEvent::read(HUMAN, &mut BitReader::new(&bytes[..len]));
            }
        }
    }

    #[test]
    fn character_info_round_trips_with_and_without_its_optional_parts() {
        let mut info = CharacterInfoState {
            id: 5,
            name: "New".to_owned(),
            original_name: Some("Old".to_owned()),
            head_tags: vec!["head1".to_owned()],
            attachments: [1, 2, 3, 4],
            colors: [[1, 2, 3], [4, 5, 6], [7, 8, 9]],
            hire_reputation: Some(("coalition".to_owned(), 25.0)),
            job: Some(JobState {
                job: 123,
                variant: 1,
                skills: vec![SkillState {
                    skill: "helm".to_owned(),
                    level: 30.0,
                }],
            }),
            experience: 450,
            talent_points: Int(3),
            ..CharacterInfoState::default()
        };
        for _ in 0..2 {
            let mut w = BitWriter::new();
            write_wire(&info, &mut w);
            let bytes = w.finish();
            let back: CharacterInfoState =
                read_wire(&mut BitReader::new(&bytes)).expect("reads back");
            assert_eq!(back, info);
            info.original_name = None;
            info.hire_reputation = None;
            info.job = None;
        }
    }
}
