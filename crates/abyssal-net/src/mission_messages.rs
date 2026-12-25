// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server tells of the missions of a round: what each brought at the start (in the finalize
//! message) and how it goes on (`Mission` messages).
//!
//! Rules: `docs/specs/net-missions.md` §4, §5.

use abyssal_content::missions::MissionClass;

use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{
    Codec, ReadCodec, Var, Wire, WriteCodec, list, list_u8, list_u16, read_wire, wire_struct,
    write_wire,
};
use crate::entity_spawner::{CharacterSpawn, ItemSpawn, LimbHealths};
use crate::error::{NetError, NetResult};

/// The least bits an item takes: bounds a hostile count.
const ITEM_BITS: usize = 150;
/// The least bits a character takes.
const CHARACTER_BITS: usize = 100;

/// What reading a mission's data needs to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissionShape {
    /// The class; `None`: the content does not know the mission.
    pub class: Option<MissionClass>,
    /// Salvage: its targets. Minerals: the kinds it wants.
    pub count: usize,
}

/// A character and what it carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passenger {
    /// The character.
    pub character: CharacterSpawn,
    /// Its belongings.
    pub items: Vec<ItemSpawn>,
}

/// Somebody in an abandoned outpost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutpostPerson {
    /// Who.
    pub who: Passenger,
    /// To be beaten.
    pub kill: bool,
    /// To be saved.
    pub rescue: bool,
}

/// A passenger of an escort mission.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Escortee {
    /// Who.
    pub who: Passenger,
    /// With plans of their own.
    pub terrorist: bool,
}

wire_struct! {
    /// A status effect that ran at the start of a salvage mission.
    pub struct ExecutedEffect {
        /// Which list of the target.
        pub list: u8,
        /// Which effect of it.
        pub effect: u8,
    }
}

/// The item of a salvage target.
#[derive(Debug, Clone, PartialEq)]
pub enum SalvageItem {
    /// It was in the level.
    Existing(u16),
    /// The mission made it.
    Made {
        /// The item.
        item: Box<ItemSpawn>,
        /// The target item it is in (0 = none).
        parent: u16,
    },
}

impl Default for SalvageItem {
    fn default() -> Self {
        Self::Existing(0)
    }
}

/// A salvage target that has its item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SalvageTarget {
    /// The item.
    pub item: SalvageItem,
    /// What ran at the start.
    pub effects: Vec<ExecutedEffect>,
}

/// Grown minerals of one kind.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GrownMinerals {
    /// How they are turned (rad).
    pub rotation: f32,
    /// The items.
    pub items: Vec<ItemSpawn>,
}

/// Everything of a wanted kind in the level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelevantMinerals {
    /// The item prefab.
    pub identifier: String,
    /// The items.
    pub items: Vec<u16>,
}

wire_struct! {
    /// A place to scan.
    pub struct ScanSpot {
        /// The waypoint.
        pub waypoint: u16,
        /// It is scanned.
        pub scanned: bool,
    }
}

/// What a mission brought, by class.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum MissionData {
    /// Nothing (beacon stations, places to reach, custom missions).
    #[default]
    Nothing,
    /// Crates and their contents, containers first.
    Cargo(Vec<ItemSpawn>),
    /// An abandoned outpost.
    Outpost {
        /// Things.
        items: Vec<ItemSpawn>,
        /// People.
        people: Vec<OutpostPerson>,
    },
    /// A place to clear.
    Eliminate {
        /// Targets that were there (0 = gone).
        existing: Vec<u16>,
        /// Creatures that were added.
        spawned: Vec<CharacterSpawn>,
    },
    /// The last boss.
    End {
        /// The boss.
        boss: Box<CharacterSpawn>,
        /// Its companions.
        minions: Vec<CharacterSpawn>,
    },
    /// Passengers.
    Escort(Vec<Escortee>),
    /// Minerals.
    Mineral {
        /// Numbers of the caves with some (255 = none).
        caves: Vec<u8>,
        /// One entry per wanted kind.
        grown: Vec<GrownMinerals>,
        /// Likewise.
        relevant: Vec<RelevantMinerals>,
    },
    /// Monsters.
    Monster(Vec<CharacterSpawn>),
    /// A nest.
    Nest {
        /// The number of its cave (255 = none).
        cave: u8,
        /// Where it is (px).
        position: [f32; 2],
        /// The eggs.
        items: Vec<ItemSpawn>,
    },
    /// Items to find.
    Salvage {
        /// Characters beside them.
        people: Vec<Passenger>,
        /// One entry per target; `None`: it has no item.
        targets: Vec<Option<SalvageTarget>>,
    },
    /// A ruin to scan.
    Scan {
        /// The scanners and what they came in.
        items: Vec<ItemSpawn>,
        /// The places.
        spots: Vec<ScanSpot>,
    },
    /// The crew of a submarine.
    Encounter(Vec<Passenger>),
}

/// A mission as the finalize message tells of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissionStart {
    /// Its state.
    pub state: i32,
    /// What it brought.
    pub data: MissionData,
}

/// Codes `count` characters.
fn characters<C: Codec>(
    all: &mut Vec<CharacterSpawn>,
    count: usize,
    limbs: LimbHealths<'_>,
    c: &mut C,
) -> NetResult<()> {
    reserve(all, count, CHARACTER_BITS, c)?;
    all.iter_mut().try_for_each(|x| x.code(limbs, c))
}

/// Makes room for `count` elements of at least `min_bits`, when reading.
fn reserve<T: Default, C: Codec>(
    all: &mut Vec<T>,
    count: usize,
    min_bits: usize,
    c: &C,
) -> NetResult<()> {
    if C::READING {
        if count.saturating_mul(min_bits) > c.bits_left() {
            return Err(NetError::Malformed(format!(
                "{count} mission entities in {} bits",
                c.bits_left()
            )));
        }
        all.clear();
        all.resize_with(count, T::default);
    }
    Ok(())
}

fn count_u8<T, C: Codec>(all: &[T], c: &mut C) -> NetResult<usize> {
    let mut count = all.len().min(usize::from(u8::MAX)) as u8;
    c.u8(&mut count)?;
    Ok(usize::from(count))
}

fn count_u16<T, C: Codec>(all: &[T], c: &mut C) -> NetResult<usize> {
    let mut count = all.len().min(usize::from(u16::MAX)) as u16;
    c.u16(&mut count)?;
    Ok(usize::from(count))
}

impl Passenger {
    /// Codes the character, then what `between` stands for, then its belongings.
    fn code<C: Codec>(
        &mut self,
        limbs: LimbHealths<'_>,
        c: &mut C,
        between: impl FnOnce(&mut C) -> NetResult<()>,
    ) -> NetResult<()> {
        self.character.code(limbs, c)?;
        between(c)?;
        list_u16(&mut self.items, ITEM_BITS, c)
    }
}

impl SalvageTarget {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut existing = matches!(self.item, SalvageItem::Existing(_));
        c.bool(&mut existing)?;
        if C::READING && !existing {
            self.item = SalvageItem::Made {
                item: Box::default(),
                parent: 0,
            };
        }
        match &mut self.item {
            SalvageItem::Existing(id) => c.u16(id)?,
            SalvageItem::Made { item, parent } => {
                item.code(c)?;
                c.u16(parent)?;
            }
        }
        list_u8(&mut self.effects, 16, c)
    }
}

impl MissionData {
    /// The empty data of a class.
    fn of(class: Option<MissionClass>) -> NetResult<Self> {
        Ok(match class {
            Some(
                MissionClass::Beacon
                | MissionClass::GoTo
                | MissionClass::Custom
                | MissionClass::Combat,
            ) => Self::Nothing,
            Some(MissionClass::Cargo) => Self::Cargo(Vec::new()),
            Some(MissionClass::AbandonedOutpost) => Self::Outpost {
                items: Vec::new(),
                people: Vec::new(),
            },
            Some(MissionClass::EliminateTargets) => Self::Eliminate {
                existing: Vec::new(),
                spawned: Vec::new(),
            },
            Some(MissionClass::End) => Self::End {
                boss: Box::default(),
                minions: Vec::new(),
            },
            Some(MissionClass::Escort) => Self::Escort(Vec::new()),
            Some(MissionClass::Mineral) => Self::Mineral {
                caves: Vec::new(),
                grown: Vec::new(),
                relevant: Vec::new(),
            },
            Some(MissionClass::Monster) => Self::Monster(Vec::new()),
            Some(MissionClass::Nest) => Self::Nest {
                cave: 0,
                position: [0.0; 2],
                items: Vec::new(),
            },
            Some(MissionClass::Salvage) => Self::Salvage {
                people: Vec::new(),
                targets: Vec::new(),
            },
            Some(MissionClass::Scan) => Self::Scan {
                items: Vec::new(),
                spots: Vec::new(),
            },
            Some(MissionClass::SubmarineEncounter) => Self::Encounter(Vec::new()),

            None => {
                return Err(NetError::Malformed(
                    "the mission has no known class".to_owned(),
                ));
            }
        })
    }

    fn code<C: Codec>(
        &mut self,
        shape: MissionShape,
        limbs: LimbHealths<'_>,
        c: &mut C,
    ) -> NetResult<()> {
        match self {
            Self::Nothing => Ok(()),
            Self::Cargo(items) => list_u16(items, ITEM_BITS, c),
            Self::Outpost { items, people } => {
                list_u16(items, ITEM_BITS, c)?;
                let n = count_u8(people, c)?;
                reserve(people, n, CHARACTER_BITS, c)?;
                people.iter_mut().try_for_each(|p| {
                    let (kill, rescue) = (&mut p.kill, &mut p.rescue);
                    p.who.code(limbs, c, |c| {
                        c.bool(kill)?;
                        c.bool(rescue)
                    })
                })
            }
            Self::Eliminate { existing, spawned } => {
                list_u16(existing, 16, c)?;
                let n = count_u16(spawned, c)?;
                characters(spawned, n, limbs, c)
            }
            Self::End { boss, minions } => {
                boss.code(limbs, c)?;
                let n = count_u8(minions, c)?;
                characters(minions, n, limbs, c)
            }
            Self::Escort(people) => {
                let n = count_u8(people, c)?;
                reserve(people, n, CHARACTER_BITS, c)?;
                people.iter_mut().try_for_each(|p| {
                    let terrorist = &mut p.terrorist;
                    p.who.code(limbs, c, |c| c.bool(terrorist))
                })
            }
            Self::Mineral {
                caves,
                grown,
                relevant,
            } => {
                list_u8(caves, 8, c)?;
                reserve(grown, shape.count, 40, c)?;
                for g in grown {
                    let n = count_u8(&g.items, c)?;
                    c.f32(&mut g.rotation)?;
                    list(&mut g.items, n, ITEM_BITS, c)?;
                }
                reserve(relevant, shape.count, 16, c)?;
                relevant.iter_mut().try_for_each(|r| {
                    c.string(&mut r.identifier)?;
                    list_u8(&mut r.items, 16, c)
                })
            }
            Self::Monster(all) => {
                let n = count_u8(all, c)?;
                characters(all, n, limbs, c)
            }
            Self::Nest {
                cave,
                position,
                items,
            } => {
                c.u8(cave)?;
                position.code(c)?;
                list_u16(items, ITEM_BITS, c)
            }
            Self::Salvage { people, targets } => {
                let n = count_u8(people, c)?;
                reserve(people, n, CHARACTER_BITS, c)?;
                for p in people {
                    p.code(limbs, c, |_| Ok(()))?;
                }
                reserve(targets, shape.count, 1, c)?;
                for t in targets {
                    let mut found = t.is_some();
                    c.bool(&mut found)?;
                    if C::READING && found {
                        *t = Some(SalvageTarget::default());
                    }
                    if let Some(t) = t {
                        t.code(c)?;
                    }
                }
                Ok(())
            }
            Self::Scan { items, spots } => {
                list_u16(items, ITEM_BITS, c)?;
                list_u8(spots, 17, c)
            }
            Self::Encounter(crew) => {
                let n = count_u8(crew, c)?;
                reserve(crew, n, CHARACTER_BITS, c)?;
                crew.iter_mut()
                    .try_for_each(|p| p.code(limbs, c, |_| Ok(())))
            }
        }
    }

    /// Every item it creates, with the ones people carry.
    pub fn items(&self) -> Vec<&ItemSpawn> {
        match self {
            Self::Nothing | Self::Eliminate { .. } | Self::End { .. } | Self::Monster(_) => {
                Vec::new()
            }
            Self::Cargo(items) | Self::Nest { items, .. } | Self::Scan { items, .. } => {
                items.iter().collect()
            }
            Self::Outpost { items, people } => { items.iter() }
                .chain(people.iter().flat_map(|p| &p.who.items))
                .collect(),
            Self::Escort(people) => people.iter().flat_map(|p| &p.who.items).collect(),
            Self::Mineral { grown, .. } => grown.iter().flat_map(|g| &g.items).collect(),
            Self::Salvage { people, targets } => {
                let made = targets.iter().flatten().filter_map(|t| match &t.item {
                    SalvageItem::Made { item, .. } => Some(&**item),
                    SalvageItem::Existing(_) => None,
                });
                { people.iter().flat_map(|p| &p.items) }
                    .chain(made)
                    .collect()
            }
            Self::Encounter(crew) => crew.iter().flat_map(|p| &p.items).collect(),
        }
    }

    /// Every character it creates.
    pub fn characters(&self) -> Vec<&CharacterSpawn> {
        match self {
            Self::Nothing
            | Self::Cargo(_)
            | Self::Mineral { .. }
            | Self::Nest { .. }
            | Self::Scan { .. } => Vec::new(),
            Self::Outpost { people, .. } => people.iter().map(|p| &p.who.character).collect(),
            Self::Eliminate { spawned, .. } => spawned.iter().collect(),
            Self::End { boss, minions } => std::iter::once(&**boss).chain(minions).collect(),
            Self::Escort(people) => people.iter().map(|p| &p.who.character).collect(),
            Self::Monster(all) => all.iter().collect(),
            Self::Salvage { people, .. } | Self::Encounter(people) => {
                people.iter().map(|p| &p.character).collect()
            }
        }
    }
}

impl MissionStart {
    /// Reads the data of a mission of this shape.
    pub fn read(shape: MissionShape, limbs: LimbHealths<'_>, r: &mut BitReader) -> NetResult<Self> {
        let state = i32::from(r.read_i16()?);
        let mut data = MissionData::of(shape.class)?;
        data.code(shape, limbs, &mut ReadCodec(r))?;
        Ok(Self { state, data })
    }

    /// Writes it.
    pub fn write(
        &self,
        shape: MissionShape,
        limbs: LimbHealths<'_>,
        w: &mut BitWriter,
    ) -> NetResult<()> {
        w.write_u16(self.state as u16);
        self.data.clone().code(shape, limbs, &mut WriteCodec(w))
    }

    /// The largest entity id it creates.
    #[must_use]
    pub fn last_id(&self) -> Option<u16> {
        let items = self.data.items().into_iter().map(|i| i.entity_id);
        let characters = self.data.characters().into_iter().map(|c| c.entity_id);
        items.chain(characters).max()
    }
}

/// What a `Mission` message adds to the state, by class.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum MissionDetail {
    /// Nothing.
    #[default]
    None,
    /// How far every item of a salvage mission is.
    Salvage(Vec<u8>),
    /// The places to scan.
    Scan(Vec<ScanSpot>),
    /// How two teams stand (`net-pvp.md` §3.2).
    Combat(CombatState),
}

wire_struct! {
    /// How often a client has died and killed.
    pub struct ClientTally {
        /// The client's number.
        pub client: u8,
        /// Deaths.
        pub deaths: Var,
        /// Kills.
        pub kills: Var,
    }
}

wire_struct! {
    /// How often a bot has died and killed.
    pub struct BotTally {
        /// The number of its info.
        pub info: u16,
        /// Deaths.
        pub deaths: Var,
        /// Kills.
        pub kills: Var,
    }
}

/// The score of a combat mission and who has killed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CombatState {
    /// The points of both teams.
    pub scores: [u16; 2],
    /// The clients who have died or killed.
    pub clients: Vec<ClientTally>,
    /// The bots who have.
    pub bots: Vec<BotTally>,
}

impl CombatState {
    fn read(r: &mut BitReader) -> NetResult<Self> {
        let scores = [r.read_u16()?, r.read_u16()?];
        let mut state = Self {
            scores,
            ..Self::default()
        };
        let c = &mut ReadCodec(r);
        list_var(&mut state.clients, 24, c)?;
        list_var(&mut state.bots, 32, c)?;
        Ok(state)
    }

    fn write(&self, w: &mut BitWriter) {
        for score in self.scores {
            w.write_u16(score);
        }
        w.write_var_u32(u32::try_from(self.clients.len()).unwrap_or(0));
        for tally in &self.clients {
            write_wire(tally, w);
        }
        w.write_var_u32(u32::try_from(self.bots.len()).unwrap_or(0));
        for tally in &self.bots {
            write_wire(tally, w);
        }
    }
}

/// A list after its length as a variable number.
fn list_var<T: Wire + Default, C: Codec>(
    all: &mut Vec<T>,
    min_bits: usize,
    c: &mut C,
) -> NetResult<()> {
    let mut count = u32::try_from(all.len()).unwrap_or(u32::MAX);
    c.var_u32(&mut count)?;
    list(all, count as usize, min_bits, c)
}

/// A `Mission` message: how a mission stands now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissionUpdate {
    /// Its place in the round's list (255: none).
    pub index: u8,
    /// Its state.
    pub state: i32,
    /// What its class adds.
    pub detail: MissionDetail,
}

impl MissionUpdate {
    /// Reads the body; `class` gives the class of a mission by its place.
    pub fn read(
        class: impl FnOnce(u8) -> Option<MissionClass>,
        r: &mut BitReader,
    ) -> NetResult<Self> {
        let index = r.read_byte()?;
        let state = i32::from(r.read_i16()?);
        let detail = match class(index) {
            Some(MissionClass::Salvage) => {
                let count = r.read_byte()?;
                let states = (0..count)
                    .map(|_| r.read_byte())
                    .collect::<NetResult<_>>()?;
                MissionDetail::Salvage(states)
            }
            Some(MissionClass::Scan) => {
                let count = usize::from(r.read_byte()?);
                let spots = (0..count).map(|_| read_wire(r)).collect::<NetResult<_>>()?;
                MissionDetail::Scan(spots)
            }
            Some(MissionClass::Combat) => MissionDetail::Combat(CombatState::read(r)?),
            _ => MissionDetail::None,
        };
        Ok(Self {
            index,
            state,
            detail,
        })
    }

    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_byte(self.index);
        w.write_u16(self.state as u16);
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        match &self.detail {
            MissionDetail::None => {}
            MissionDetail::Salvage(states) => {
                w.write_byte(count(states.len()));
                w.write_bytes(&states[..usize::from(count(states.len()))]);
            }
            MissionDetail::Scan(spots) => {
                w.write_byte(count(spots.len()));
                for spot in spots.iter().take(usize::from(u8::MAX)) {
                    write_wire(spot, w);
                }
            }
            MissionDetail::Combat(state) => state.write(w),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMBS: fn(&str, &str) -> i32 = |_, _| 6;

    fn item(id: u16) -> ItemSpawn {
        ItemSpawn {
            prefab_original_name: "Crate".to_owned(),
            prefab_identifier: "metalcrate".to_owned(),
            entity_id: id,
            ..ItemSpawn::default()
        }
    }

    fn character(id: u16) -> CharacterSpawn {
        CharacterSpawn {
            entity_id: id,
            species_name: "crawler".to_owned(),
            seed: "s".to_owned(),
            ..CharacterSpawn::default()
        }
    }

    fn passenger(id: u16) -> Passenger {
        Passenger {
            character: character(id),
            items: vec![item(id + 1), item(id + 2)],
        }
    }

    fn check(class: MissionClass, count: usize, data: MissionData, last: Option<u16>) {
        let shape = MissionShape {
            class: Some(class),
            count,
        };
        let start = MissionStart { state: -1, data };
        assert_eq!(start.last_id(), last, "{class:?}");
        let mut w = BitWriter::new();
        // Not at the start of a byte: the finalize message packs bits.
        w.write_bool(true);
        start.write(shape, &LIMBS, &mut w).expect("writes");
        w.write_bool(true);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert!(r.read_bool().expect("a bit"));
        let back = MissionStart::read(shape, &LIMBS, &mut r).expect("reads");
        assert_eq!(back, start, "{class:?}");
        assert!(
            r.read_bool().expect("a bit"),
            "{class:?}: all of it is read"
        );
        for len in 0..bytes.len() {
            let _ = MissionStart::read(shape, &LIMBS, &mut BitReader::new(&bytes[..len]));
        }
    }

    #[test]
    fn every_class_round_trips() {
        use MissionClass as K;
        check(K::Beacon, 0, MissionData::Nothing, None);
        check(
            K::Cargo,
            0,
            MissionData::Cargo(vec![item(5), item(6)]),
            Some(6),
        );
        let person = |kill| OutpostPerson {
            who: passenger(20),
            kill,
            rescue: !kill,
        };
        let outpost = MissionData::Outpost {
            items: vec![item(3)],
            people: vec![person(true), person(false)],
        };
        check(K::AbandonedOutpost, 0, outpost, Some(22));
        let eliminate = MissionData::Eliminate {
            existing: vec![7, 0, 9],
            spawned: vec![character(12)],
        };
        check(K::EliminateTargets, 0, eliminate, Some(12));
        let end = MissionData::End {
            boss: Box::new(character(1)),
            minions: vec![character(2), character(3)],
        };
        check(K::End, 0, end, Some(3));
        let escort = Escortee {
            who: passenger(40),
            terrorist: true,
        };
        check(K::Escort, 0, MissionData::Escort(vec![escort]), Some(42));
        let kind = |id: u16| GrownMinerals {
            rotation: 0.5,
            items: vec![item(id)],
        };
        let mineral = MissionData::Mineral {
            caves: vec![0, 255],
            grown: vec![kind(50), kind(51)],
            relevant: vec![
                RelevantMinerals {
                    identifier: "titanium".to_owned(),
                    items: vec![50, 8],
                },
                RelevantMinerals::default(),
            ],
        };
        check(K::Mineral, 2, mineral, Some(51));
        check(
            K::Monster,
            0,
            MissionData::Monster(vec![character(60)]),
            Some(60),
        );
        let nest = MissionData::Nest {
            cave: 1,
            position: [10.5, -4.0],
            items: vec![item(70)],
        };
        check(K::Nest, 0, nest, Some(70));
        let made = SalvageTarget {
            item: SalvageItem::Made {
                item: Box::new(item(80)),
                parent: 79,
            },
            effects: vec![ExecutedEffect { list: 1, effect: 2 }],
        };
        let salvage = MissionData::Salvage {
            people: vec![passenger(30)],
            targets: vec![Some(made), None, Some(SalvageTarget::default())],
        };
        check(K::Salvage, 3, salvage, Some(80));
        let scan = MissionData::Scan {
            items: vec![item(90)],
            spots: vec![ScanSpot {
                waypoint: 4,
                scanned: true,
            }],
        };
        check(K::Scan, 0, scan, Some(90));
        check(
            K::SubmarineEncounter,
            0,
            MissionData::Encounter(vec![passenger(100)]),
            Some(102),
        );
    }

    #[test]
    fn unknown_classes_are_errors() {
        let shape = MissionShape {
            class: None,
            count: 0,
        };
        let bytes = [0u8; 8];
        assert!(MissionStart::read(shape, &LIMBS, &mut BitReader::new(&bytes)).is_err());
    }

    /// The bytes as the original writes them, put together by hand.
    #[test]
    fn a_fight_is_told_like_the_original_tells_it() {
        let tally = |client, deaths, kills| ClientTally {
            client,
            deaths: Var(deaths),
            kills: Var(kills),
        };
        let update = MissionUpdate {
            index: 0,
            state: 2,
            detail: MissionDetail::Combat(CombatState {
                scores: [30, 0x0102],
                clients: vec![tally(1, 3, 0), tally(4, 0, 200)],
                bots: vec![BotTally {
                    info: 7,
                    deaths: Var(1),
                    kills: Var(0),
                }],
            }),
        };
        let mut w = BitWriter::new();
        update.write(&mut w);
        let bytes = w.finish();
        let expected = [
            0, 2, 0, 30, 0, 2, 1, 2, 1, 3, 0, 4, 0, 0xC8, 1, 1, 7, 0, 1, 0,
        ];
        assert_eq!(bytes, expected);
        let read = MissionUpdate::read(|_| Some(MissionClass::Combat), &mut BitReader::new(&bytes));
        assert_eq!(read, Ok(update));
        for len in 0..bytes.len() {
            let mut r = BitReader::new(&bytes[..len]);
            assert!(MissionUpdate::read(|_| Some(MissionClass::Combat), &mut r).is_err());
        }
    }

    #[test]
    fn updates_round_trip() {
        for (class, detail) in [
            (MissionClass::Monster, MissionDetail::None),
            (MissionClass::Salvage, MissionDetail::Salvage(vec![0, 3])),
            (
                MissionClass::Scan,
                MissionDetail::Scan(vec![
                    ScanSpot {
                        waypoint: 77,
                        scanned: true,
                    },
                    ScanSpot::default(),
                ]),
            ),
        ] {
            let update = MissionUpdate {
                index: 1,
                state: 5,
                detail,
            };
            let mut w = BitWriter::new();
            update.write(&mut w);
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            let back = MissionUpdate::read(|i| (i == 1).then_some(class), &mut r);
            assert_eq!(back.expect("reads"), update);
            assert!(r.bits_remaining() < 8);
        }
    }
}
