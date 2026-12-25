// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event bodies of the entities that are neither items nor characters, server to client: hulls,
//! walls, submarines, the level, its objects and the respawn manager.
//!
//! Rules: `docs/specs/net-entity-events.md` §7, §8, §10.

use abyssal_sim::sim::net::stains::NetPaint;
use abyssal_sim::{EntityId, Simulation};

use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{
    Codec, Fraction, Fraction16, Int, Quant, ReadCodec, Wire, WriteCodec, list, list_ranged,
    list_u8, wire_struct,
};
use crate::error::{NetError, NetResult};

/// Fires sent per hull.
const MAX_FIRES: i32 = 16;
/// Decals per hull.
const MAX_DECALS: i32 = 10;
/// Background sections sent per event (one more is sent, see [`HullEvent::Sections`]).
pub(crate) const SECTIONS_PER_EVENT: usize = 16;

wire_struct! {
    /// A fire, relative to its hull.
    pub struct FireState {
        /// Horizontal position.
        pub x: Fraction,
        /// Vertical position.
        pub y: Fraction,
        /// Width.
        pub width: Fraction,
    }
}

/// Oxygen, water and fire of a hull.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HullStatus {
    /// Oxygen in percent.
    pub oxygen: Quant<0, 100, 8>,
    /// Water volume (px²).
    pub water: f32,
    /// The fires.
    pub fires: Vec<FireState>,
}

impl Wire for HullStatus {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.oxygen.code(c)?;
        c.f32(&mut self.water)?;
        list_ranged(&mut self.fires, MAX_FIRES, 24, c)
    }
}

wire_struct! {
    /// A decal, relative to its hull.
    pub struct DecalState {
        /// The prefab's uint identifier.
        pub prefab: u32,
        /// The sprite.
        pub sprite: u8,
        /// Horizontal position.
        pub x: Fraction,
        /// Vertical position.
        pub y: Fraction,
        /// Scale.
        pub scale: Quant<0, 2, 12>,
        /// Opacity.
        pub alpha: Fraction,
    }
}

wire_struct! {
    /// The paint on one background section.
    pub struct SectionPaint {
        /// Strength.
        pub strength: Fraction,
        /// Colour (red in the lowest byte).
        pub color: u32,
    }
}

wire_struct! {
    /// A flower or leaf of ballast flora.
    pub struct FloraFoliage {
        /// Sprite variant, -1 = none.
        pub variant: Int<-1, 15>,
        /// Rotation in degrees.
        pub rotation: Quant<0, 360, 8>,
        /// Scale.
        pub scale: Quant<0, 2, 8>,
    }
}

wire_struct! {
    /// A new branch of ballast flora.
    pub struct FloraBranch {
        /// The branch it grew from.
        pub parent: i32,
        /// Its id.
        pub id: i32,
        /// Part of the root.
        pub root_growth: bool,
        /// Its shape.
        pub shape: Int<0, 15>,
        /// The sides it is connected at.
        pub sides: Int<0, 15>,
        /// Flower.
        pub flower: FloraFoliage,
        /// Leaf.
        pub leaf: FloraFoliage,
        /// Maximum health.
        pub max_health: u16,
        /// Grid position.
        pub position: [i32; 2],
        /// The index of the parent branch, -1 = none.
        pub parent_index: i32,
    }
}

/// What ballast flora did.
#[derive(Debug, Clone, PartialEq)]
pub enum FloraChange {
    /// It appeared.
    Spawn {
        /// The prefab.
        prefab: String,
        /// Position in the hull.
        offset: [f32; 2],
    },
    /// It died.
    Kill,
    /// A branch grew.
    Branch(FloraBranch),
    /// A branch is gone.
    BranchRemoved(i32),
    /// A branch was hurt.
    BranchDamage {
        /// The branch.
        id: i32,
        /// Its health.
        health: f32,
    },
    /// It took hold of an item (with the branch that did), or let it go.
    Infect {
        /// The item.
        item: u16,
        /// The branch, -1 = unknown; `None` = let go.
        infector: Option<i32>,
    },
    /// It was removed.
    Remove,
}

/// Ballast flora of a hull.
#[derive(Debug, Clone, PartialEq)]
pub struct FloraEvent {
    /// What it did.
    pub change: FloraChange,
    /// Seconds of its power use.
    pub power_timer: f32,
}

impl FloraEvent {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        use FloraChange as F;
        let mut kind = match self.change {
            F::Spawn { .. } => 0,
            F::Kill => 1,
            F::Branch(_) => 2,
            F::BranchRemoved(_) => 3,
            F::BranchDamage { .. } => 4,
            F::Infect { .. } => 5,
            F::Remove => 6u8,
        };
        c.u8(&mut kind)?;
        if C::READING {
            self.change = match kind {
                0 => F::Spawn {
                    prefab: String::new(),
                    offset: [0.0; 2],
                },
                1 => F::Kill,
                2 => F::Branch(FloraBranch::default()),
                3 => F::BranchRemoved(0),
                4 => F::BranchDamage { id: 0, health: 0.0 },
                5 => F::Infect {
                    item: 0,
                    infector: None,
                },
                6 => F::Remove,
                n => return Err(NetError::Malformed(format!("unknown flora event {n}"))),
            };
        }
        match &mut self.change {
            F::Spawn { prefab, offset } => {
                c.string(prefab)?;
                offset.code(c)?;
            }
            F::Kill | F::Remove => {}
            F::Branch(b) => b.code(c)?,
            F::BranchRemoved(id) => c.i32(id)?,
            F::BranchDamage { id, health } => {
                c.i32(id)?;
                c.f32(health)?;
            }
            F::Infect { item, infector } => {
                c.u16(item)?;
                infector.code(c)?;
            }
        }
        c.f32(&mut self.power_timer)
    }
}

/// A hull event (§7).
#[derive(Debug, Clone, PartialEq)]
pub enum HullEvent {
    /// Oxygen, water, fire.
    Status(HullStatus),
    /// All decals.
    Decals(Vec<DecalState>),
    /// The paint of a sector. Sector `s` covers the sections `s * 16 ..= (s + 1) * 16`: the last
    /// one is sent again as the first of the next sector.
    Sections {
        /// The sector.
        sector: i32,
        /// The sections' paint.
        paint: Vec<SectionPaint>,
    },
    /// Ballast flora.
    Flora(FloraEvent),
}

/// The paint of a sector as the simulation has it, for a room with `count` sections.
pub(crate) fn paint_event(
    sim: &Simulation,
    hull: u16,
    sector: usize,
    count: usize,
) -> Option<HullEvent> {
    let first = sector * SECTIONS_PER_EVENT;
    let last = (first + SECTIONS_PER_EVENT).min(count.checked_sub(1)?);
    let paint = sim.net_paint(EntityId(hull), first, (last + 1).checked_sub(first)?);
    Some(HullEvent::Sections {
        sector: i32::try_from(sector).ok()?,
        paint: paint
            .iter()
            .map(|p| SectionPaint {
                strength: Quant(p.strength.clamp(0.0, 1.0)),
                color: u32::from_le_bytes(p.color),
            })
            .collect(),
    })
}

/// The paint an event carries, with the first section it is for.
pub(crate) fn paint_of(sector: i32, paint: &[SectionPaint]) -> (usize, Vec<NetPaint>) {
    let first = usize::try_from(sector).unwrap_or(0) * SECTIONS_PER_EVENT;
    let paint = paint.iter().map(|p| NetPaint {
        color: p.color.to_le_bytes(),
        strength: p.strength.0,
    });
    (first, paint.collect())
}

impl HullEvent {
    /// The highest event number.
    pub const LAST_KIND: i32 = 3;

    fn code<C: Codec>(&mut self, section_count: usize, c: &mut C) -> NetResult<()> {
        let mut kind = match self {
            Self::Status(_) => 0,
            Self::Decals(_) => 1,
            Self::Sections { .. } => 2,
            Self::Flora(_) => 3,
        };
        c.ranged_i32(&mut kind, 0, 3)?;
        if C::READING {
            *self = match kind {
                0 => Self::Status(HullStatus::default()),
                1 => Self::Decals(Vec::new()),
                2 => Self::Sections {
                    sector: 0,
                    paint: Vec::new(),
                },
                _ => Self::Flora(FloraEvent {
                    change: FloraChange::Kill,
                    power_timer: 0.0,
                }),
            };
        }
        match self {
            Self::Status(s) => s.code(c),
            Self::Decals(d) => list_ranged(d, MAX_DECALS, 76, c),
            Self::Sections { sector, paint } => {
                let last = section_count.saturating_sub(1);
                c.ranged_i32(sector, 0, i32::try_from(last).unwrap_or(i32::MAX))?;
                let start = usize::try_from(*sector).unwrap_or(0) * SECTIONS_PER_EVENT;
                let end = (start + SECTIONS_PER_EVENT).min(last);
                let count = (end + 1).saturating_sub(start);
                list(paint, count, 40, c)
            }
            Self::Flora(f) => f.code(c),
        }
    }

    /// Reads the event of a hull with `section_count` background sections.
    pub fn read(section_count: usize, r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::Decals(Vec::new());
        event.code(section_count, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event.
    pub fn write(&self, section_count: usize, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(section_count, &mut WriteCodec(w))
    }
}

/// A wall event (§8): the damage of every section, as a fraction of the wall's health.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WallEvent(pub Vec<Fraction>);

impl Wire for WallEvent {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.0, 8, c)
    }
}

wire_struct! {
    /// A submarine event (§10.1): a layer is switched on or off.
    pub struct SubmarineEvent {
        /// The layer.
        pub layer: String,
        /// Switched on.
        pub enabled: bool,
        /// How much the camera shakes.
        pub shake: f32,
        /// The push the submarine gets.
        pub acceleration: [f32; 2],
    }
}

wire_struct! {
    /// The place of a moving level wall.
    pub struct MovingWall {
        /// Position (sim units).
        pub position: [f32; 2],
        /// The phase of its movement, as a fraction of a full turn.
        pub phase: Fraction16,
    }
}

/// A level event (§10.2).
#[derive(Debug, Clone, PartialEq)]
pub enum LevelEvent {
    /// The damage of one destructible wall.
    Wall {
        /// The extra wall's index (65535 = unknown).
        index: u16,
        /// Damage in 255ths of its health.
        damage: u8,
    },
    /// The places of all moving walls.
    MovingWalls(Vec<MovingWall>),
}

impl LevelEvent {
    fn code<C: Codec>(&mut self, moving_walls: usize, c: &mut C) -> NetResult<()> {
        let mut kind = u8::from(matches!(self, Self::MovingWalls(_)));
        c.u8(&mut kind)?;
        if C::READING {
            *self = match kind {
                0 => Self::Wall {
                    index: 0,
                    damage: 0,
                },
                1 => Self::MovingWalls(Vec::new()),
                n => return Err(NetError::Malformed(format!("unknown level event {n}"))),
            };
        }
        match self {
            Self::Wall { index, damage } => {
                c.u16(index)?;
                c.u8(damage)
            }
            Self::MovingWalls(walls) => list(walls, moving_walls, 80, c),
        }
    }

    /// Reads the event of a level with `moving_walls` walls that are not static.
    pub fn read(moving_walls: usize, r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::MovingWalls(Vec::new());
        event.code(moving_walls, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event.
    pub fn write(&self, moving_walls: usize, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(moving_walls, &mut WriteCodec(w))
    }
}

/// What a level object sends (from its prefab).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LevelObjectLayout {
    /// It takes damage like a wall.
    pub takes_damage: bool,
    /// Per synced trigger: does it send its force fluctuation, does it send its timer.
    pub triggers: Vec<(bool, bool)>,
}

/// The state of a level object's trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TriggerState {
    /// The force fluctuation.
    pub fluctuation: Option<Fraction>,
    /// The time it stays triggered, as a fraction of its delay.
    pub timer: Option<Fraction16>,
}

/// A level object event (§10.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelObjectEvent {
    /// The object's index.
    pub object: i32,
    /// Health, as a fraction of its maximum.
    pub health: Option<Fraction>,
    /// The synced triggers, in order.
    pub triggers: Vec<TriggerState>,
}

impl LevelObjectEvent {
    fn code<C: Codec>(&mut self, layouts: &[LevelObjectLayout], c: &mut C) -> NetResult<()> {
        // Matches original behaviour: the bound is the count, not the last index.
        let max = i32::try_from(layouts.len()).unwrap_or(i32::MAX);
        c.ranged_i32(&mut self.object, 0, max)?;
        let layout = usize::try_from(self.object)
            .ok()
            .and_then(|i| layouts.get(i))
            .ok_or_else(|| NetError::Malformed(format!("no level object {}", self.object)))?;
        if C::READING {
            self.health = layout.takes_damage.then(Fraction::default);
            self.triggers = layout
                .triggers
                .iter()
                .map(|&(fluctuation, timer)| TriggerState {
                    fluctuation: fluctuation.then(Fraction::default),
                    timer: timer.then(Fraction16::default),
                })
                .collect();
        }
        if let Some(h) = &mut self.health {
            h.code(c)?;
        }
        for t in &mut self.triggers {
            if let Some(f) = &mut t.fluctuation {
                f.code(c)?;
            }
            if let Some(f) = &mut t.timer {
                f.code(c)?;
            }
        }
        Ok(())
    }

    /// Reads an event; `layouts` are the level's objects in order.
    pub fn read(layouts: &[LevelObjectLayout], r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::default();
        event.code(layouts, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event.
    pub fn write(&self, layouts: &[LevelObjectLayout], w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(layouts, &mut WriteCodec(w))
    }
}

/// What a team's respawn shuttle does.
#[derive(Debug, Clone, PartialEq)]
pub enum RespawnPhase {
    /// Waiting for players to bring back.
    Waiting {
        /// Players who wait.
        pending: u16,
        /// Players needed.
        required: u16,
        /// This client has yet to decide how it comes back.
        decision_pending: bool,
        /// This client chose a new bot on the shuttle.
        bot_chosen: bool,
        /// The countdown runs.
        countdown: bool,
        /// Seconds until the shuttle comes.
        seconds: f32,
    },
    /// Bringing them.
    Transporting {
        /// The countdown to the return runs.
        countdown: bool,
        /// Longest transport time in seconds.
        max_seconds: f32,
        /// Seconds until the return.
        seconds: f32,
    },
    /// Flying back.
    Returning,
}

/// One team's respawn state.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamRespawn {
    /// The team.
    pub team: u8,
    /// Its state.
    pub phase: RespawnPhase,
}

impl Default for TeamRespawn {
    fn default() -> Self {
        Self {
            team: 0,
            phase: RespawnPhase::Returning,
        }
    }
}

impl Wire for TeamRespawn {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        use RespawnPhase as P;
        c.u8(&mut self.team)?;
        let mut kind = match self.phase {
            P::Waiting { .. } => 0,
            P::Transporting { .. } => 1,
            P::Returning => 2,
        };
        c.ranged_i32(&mut kind, 0, 3)?;
        if C::READING {
            self.phase = match kind {
                0 => P::Waiting {
                    pending: 0,
                    required: 0,
                    decision_pending: false,
                    bot_chosen: false,
                    countdown: false,
                    seconds: 0.0,
                },
                1 => P::Transporting {
                    countdown: false,
                    max_seconds: 0.0,
                    seconds: 0.0,
                },
                2 => P::Returning,
                n => return Err(NetError::Malformed(format!("unknown respawn state {n}"))),
            };
        }
        match &mut self.phase {
            P::Waiting {
                pending,
                required,
                decision_pending,
                bot_chosen,
                countdown,
                seconds,
            } => {
                c.u16(pending)?;
                c.u16(required)?;
                c.bool(decision_pending)?;
                c.bool(bot_chosen)?;
                c.bool(countdown)?;
                c.f32(seconds)
            }
            P::Transporting {
                countdown,
                max_seconds,
                seconds,
            } => {
                c.bool(countdown)?;
                c.f32(max_seconds)?;
                c.f32(seconds)
            }
            P::Returning => Ok(()),
        }
    }
}

/// What a respawn manager event says to one client alone (`net-respawn.md` §6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RespawnChoice {
    /// The server waits for the answer whether they come back in this round.
    pub pending: bool,
    /// They come with the next shuttle as the bot they have chosen.
    pub bot_chosen: bool,
}

impl RespawnChoice {
    /// Puts it into the state of a team, which has room for it while players wait.
    pub fn write_into(self, phase: &mut RespawnPhase) {
        if let RespawnPhase::Waiting {
            decision_pending,
            bot_chosen,
            ..
        } = phase
        {
            (*decision_pending, *bot_chosen) = (self.pending, self.bot_chosen);
        }
    }
}

/// A respawn manager event (§10.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RespawnEvent {
    /// The receiving client's team.
    pub own_team: u8,
    /// Every team that respawns: one, or two in PvP.
    pub teams: Vec<TeamRespawn>,
}

impl RespawnEvent {
    fn code<C: Codec>(&mut self, teams: usize, c: &mut C) -> NetResult<()> {
        c.u8(&mut self.own_team)?;
        list(&mut self.teams, teams, 10, c)
    }

    /// Reads the event of a round with `teams` respawning teams.
    pub fn read(teams: usize, r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::default();
        event.code(teams, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event.
    pub fn write(&self, w: &mut BitWriter) -> NetResult<()> {
        let teams = self.teams.len();
        self.clone().code(teams, &mut WriteCodec(w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{read_wire, write_wire};

    #[test]
    fn hull_events_round_trip() {
        let sections = 40;
        let events = [
            HullEvent::Status(HullStatus {
                oxygen: Quant(100.0),
                water: 1234.5,
                fires: vec![FireState::default(); 2],
            }),
            HullEvent::Decals(vec![DecalState {
                prefab: 7,
                ..DecalState::default()
            }]),
            HullEvent::Flora(FloraEvent {
                change: FloraChange::Branch(FloraBranch::default()),
                power_timer: 1.0,
            }),
            HullEvent::Flora(FloraEvent {
                change: FloraChange::Infect {
                    item: 3,
                    infector: Some(-1),
                },
                power_timer: 0.0,
            }),
        ];
        for event in events {
            let mut w = BitWriter::new();
            event.write(sections, &mut w).expect("writes");
            let bytes = w.finish();
            assert_eq!(
                HullEvent::read(sections, &mut BitReader::new(&bytes)),
                Ok(event)
            );
        }
    }

    /// An inner sector overlaps the next one by a section, the last one ends with the hull.
    #[test]
    fn paint_sectors_have_the_original_lengths() {
        for (sector, sections, expected) in [(0, 40, 17), (2, 40, 8), (0, 10, 10)] {
            let mut w = BitWriter::new();
            w.write_ranged_i32(2, 0, 3);
            w.write_ranged_i32(sector, 0, sections - 1);
            for _ in 0..expected {
                w.write_byte(0);
                w.write_u32(0);
            }
            let bits = w.len_bits();
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            let event = HullEvent::read(sections as usize, &mut r).expect("reads");
            let HullEvent::Sections { paint, .. } = event else {
                panic!("not paint");
            };
            assert_eq!((paint.len(), r.bit_position()), (expected, bits));
        }
    }

    #[test]
    fn level_events_round_trip() {
        let walls = LevelEvent::MovingWalls(vec![MovingWall::default(); 3]);
        let damage = LevelEvent::Wall {
            index: 4,
            damage: 200,
        };
        for event in [walls, damage] {
            let mut w = BitWriter::new();
            event.write(3, &mut w).expect("writes");
            let bytes = w.finish();
            assert_eq!(LevelEvent::read(3, &mut BitReader::new(&bytes)), Ok(event));
        }
        let layouts = [
            LevelObjectLayout::default(),
            LevelObjectLayout {
                takes_damage: true,
                triggers: vec![(true, false), (false, true)],
            },
        ];
        let event = LevelObjectEvent {
            object: 1,
            health: Some(Quant(1.0)),
            triggers: vec![
                TriggerState {
                    fluctuation: Some(Quant(0.0)),
                    timer: None,
                },
                TriggerState {
                    fluctuation: None,
                    timer: Some(Quant(1.0)),
                },
            ],
        };
        let mut w = BitWriter::new();
        event.write(&layouts, &mut w).expect("writes");
        let bytes = w.finish();
        let read = LevelObjectEvent::read(&layouts, &mut BitReader::new(&bytes));
        assert_eq!(read, Ok(event));
        // The bound of the index is the count, so one past the end can arrive.
        let mut w = BitWriter::new();
        w.write_ranged_i32(2, 0, 2);
        let bytes = w.finish();
        assert!(LevelObjectEvent::read(&layouts, &mut BitReader::new(&bytes)).is_err());
    }

    #[test]
    fn walls_submarines_and_respawns_round_trip() {
        let wall = WallEvent(vec![Quant(0.0), Quant(1.0)]);
        let mut w = BitWriter::new();
        write_wire(&wall, &mut w);
        let bytes = w.finish();
        assert_eq!(bytes, [2, 0, 255]);
        assert_eq!(read_wire(&mut BitReader::new(&bytes)), Ok(wall));

        let respawn = RespawnEvent {
            own_team: 1,
            teams: vec![TeamRespawn {
                team: 1,
                phase: RespawnPhase::Waiting {
                    pending: 1,
                    required: 2,
                    decision_pending: true,
                    bot_chosen: false,
                    countdown: true,
                    seconds: 30.0,
                },
            }],
        };
        let mut w = BitWriter::new();
        respawn.write(&mut w).expect("writes");
        let bytes = w.finish();
        assert_eq!(
            RespawnEvent::read(1, &mut BitReader::new(&bytes)),
            Ok(respawn)
        );
    }
}
