// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign block in the server's lobby and round updates: the parts of the campaign's state
//! this client does not have yet.
//!
//! Rules: `docs/specs/net-campaign.md` §3.

use super::Place;
use super::flags::{CampaignFlag, FlagSet};
use super::trade::{Goods, PurchaseLine, SoldLine, StoreBalances, StoreLines};
use crate::bitstream::{BitReader, BitWriter};
use crate::character_events::CharacterInfoState;
use crate::codec::{Codec, Wire, list_u8, list_u16, read_wire, wire_struct, write_wire};
use crate::error::NetResult;

/// The connection number of a mission that takes place where the crew is.
const HERE: u8 = 255;

/// A part of the state with its number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Numbered<T> {
    /// The number of this state.
    pub id: u16,
    /// The state.
    pub state: T,
}

impl<T: Wire> Wire for Numbered<T> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u16(&mut self.id)?;
        self.state.code(c)
    }
}

wire_struct! {
    /// The services paid for this round, carried out at the start of the next.
    pub struct PaidRepairs {
        /// The walls of the submarine.
        pub hull: bool,
        /// Its devices.
        pub items: bool,
        /// Lost shuttles come back.
        pub shuttles: bool,
    }
}

/// A mission that can be had where the crew is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissionOffer {
    /// The mission prefab.
    pub mission: String,
    /// Which of the location's connections it leads along; `None`: it takes place here.
    pub connection: Option<u8>,
}

impl Wire for MissionOffer {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.string(&mut self.mission)?;
        let mut connection = self.connection.unwrap_or(HERE);
        c.u8(&mut connection)?;
        self.connection = (connection != HERE).then_some(connection);
        Ok(())
    }
}

/// Where the crew is and what it has chosen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapState {
    /// Everybody sees the map and has to choose where to go.
    pub force_map: bool,
    /// A click on the map takes the crew there (a console command).
    pub debug_teleport: bool,
    /// The location the crew is at.
    pub current: Place,
    /// The location it wants to go to.
    pub selected: Place,
    /// The missions on offer, in the order their numbers refer to.
    pub missions: Vec<MissionOffer>,
    /// The numbers of the chosen ones.
    pub chosen: Vec<u8>,
    /// The stores' money.
    pub balances: StoreBalances,
}

impl Wire for MapState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.bool(&mut self.force_map)?;
        c.bool(&mut self.debug_teleport)?;
        self.current.code(c)?;
        self.selected.code(c)?;
        list_u8(&mut self.missions, 8 + 8, c)?;
        list_u8(&mut self.chosen, 8, c)?;
        self.balances.code(c)
    }
}

/// The submarines the crew owns, as numbers in the server's list of submarines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnedSubs(pub Vec<u16>);

impl Wire for OwnedSubs {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u16(&mut self.0, 16, c)
    }
}

wire_struct! {
    /// An upgrade that was bought.
    pub struct UpgradeLine {
        /// The upgrade.
        pub upgrade: String,
        /// Its category.
        pub category: String,
        /// How many levels.
        pub level: u8,
    }
}

wire_struct! {
    /// An item that will be exchanged for another.
    pub struct SwapLine {
        /// The item that goes.
        pub item: u16,
        /// The prefab that comes (empty: none, the exchange is called off).
        pub replacement: String,
    }
}

/// What will be changed at the submarine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefitState {
    /// Upgrades.
    pub upgrades: Vec<UpgradeLine>,
    /// Exchanged items.
    pub swaps: Vec<SwapLine>,
}

impl Wire for RefitState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u16(&mut self.upgrades, 24, c)?;
        list_u16(&mut self.swaps, 24, c)
    }
}

/// Goods, and the stores' money with them.
#[derive(Debug, Clone, PartialEq)]
pub struct GoodsState<T> {
    /// The goods.
    pub lines: StoreLines<T>,
    /// The stores' money.
    pub balances: StoreBalances,
}

impl<T> Default for GoodsState<T> {
    fn default() -> Self {
        Self {
            lines: StoreLines::default(),
            balances: StoreBalances::default(),
        }
    }
}

impl<T: Goods> Wire for GoodsState<T> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.lines.code(c)?;
        self.balances.code(c)
    }
}

wire_struct! {
    /// The reputation with a faction.
    pub struct Standing {
        /// The faction.
        pub faction: String,
        /// The reputation.
        pub reputation: f32,
    }
}

/// The reputation with every faction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Standings(pub Vec<Standing>);

impl Wire for Standings {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.0, 8 + 32, c)
    }
}

/// The campaign block. A part that is `None` has not changed since the client last said what it
/// knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampaignUpdate {
    /// The campaign has just begun.
    pub first_round: bool,
    /// The campaign's number on this server; a client that has another one starts anew.
    pub campaign_id: u8,
    /// The round's number.
    pub round_id: u8,
    /// The number of the newest save.
    pub save_id: u16,
    /// The seed of the map.
    pub map_seed: String,
    /// Paid repairs.
    pub repairs: Option<Numbered<PaidRepairs>>,
    /// The map.
    pub map: Option<Numbered<MapState>>,
    /// The crew's submarines.
    pub owned_subs: Option<Numbered<OwnedSubs>>,
    /// Upgrades.
    pub refit: Option<Numbered<RefitState>>,
    /// Crates for buying.
    pub buy_crate: Option<Numbered<GoodsState<PurchaseLine>>>,
    /// Crates for selling from the submarine.
    pub sub_sell_crate: Option<Numbered<GoodsState<PurchaseLine>>>,
    /// What was bought.
    pub purchases: Option<Numbered<GoodsState<PurchaseLine>>>,
    /// What was sold.
    pub sales: Option<Numbered<GoodsState<SoldLine>>>,
    /// Reputation.
    pub standings: Option<Numbered<Standings>>,
    /// The character this client plays in the campaign, if it has one.
    pub character: Option<Numbered<Option<CharacterInfoState>>>,
}

impl CampaignUpdate {
    /// The parts it carries.
    #[must_use]
    pub fn parts(&self) -> FlagSet {
        use CampaignFlag as F;
        [
            (F::Repairs, self.repairs.is_some()),
            (F::Map, self.map.is_some()),
            (F::Upgrades, self.refit.is_some()),
            (F::OwnedSubs, self.owned_subs.is_some()),
            (F::BuyCrate, self.buy_crate.is_some()),
            (F::SubSellCrate, self.sub_sell_crate.is_some()),
            (F::Purchases, self.purchases.is_some()),
            (F::Sales, self.sales.is_some()),
            (F::Reputation, self.standings.is_some()),
            (F::Character, self.character.is_some()),
        ]
        .into_iter()
        .filter_map(|(flag, there)| there.then_some(flag))
        .collect()
    }

    /// Writes the block.
    pub fn write(&self, w: &mut BitWriter) {
        write_wire(self, w);
    }

    /// Reads the block.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        read_wire(r)
    }

    /// Writes whether there is a campaign, and the block at the next byte's start.
    pub fn write_optional(campaign: Option<&Self>, w: &mut BitWriter) {
        w.write_bool(campaign.is_some());
        w.write_pad_bits();
        if let Some(campaign) = campaign {
            campaign.write(w);
        }
    }

    /// Reads what [`CampaignUpdate::write_optional`] writes.
    pub fn read_optional(r: &mut BitReader) -> NetResult<Option<Box<Self>>> {
        let there = r.read_bool()?;
        r.read_pad_bits();
        there.then(|| Self::read(r).map(Box::new)).transpose()
    }
}

/// Codes a part if it is there; which parts there are stands in front of the block.
fn part<T: Wire + Default, C: Codec>(
    value: &mut Option<Numbered<T>>,
    there: bool,
    c: &mut C,
) -> NetResult<()> {
    if C::READING {
        *value = there.then(Numbered::default);
    }
    match value {
        Some(v) => v.code(c),
        None => Ok(()),
    }
}

impl Wire for CampaignUpdate {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        use CampaignFlag as F;
        let mut parts = self.parts();
        parts.code(c)?;
        c.bool(&mut self.first_round)?;
        c.u8(&mut self.campaign_id)?;
        c.u8(&mut self.round_id)?;
        c.u16(&mut self.save_id)?;
        c.string(&mut self.map_seed)?;
        part(&mut self.repairs, parts.has(F::Repairs), c)?;
        part(&mut self.map, parts.has(F::Map), c)?;
        // Matches original behaviour: the submarines come before the upgrades, against the order
        // of their numbers.
        part(&mut self.owned_subs, parts.has(F::OwnedSubs), c)?;
        part(&mut self.refit, parts.has(F::Upgrades), c)?;
        part(&mut self.buy_crate, parts.has(F::BuyCrate), c)?;
        part(&mut self.sub_sell_crate, parts.has(F::SubSellCrate), c)?;
        part(&mut self.purchases, parts.has(F::Purchases), c)?;
        part(&mut self.sales, parts.has(F::Sales), c)?;
        part(&mut self.standings, parts.has(F::Reputation), c)?;
        part(&mut self.character, parts.has(F::Character), c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::testing::{bytes_of, refuses, round_trip};
    use crate::campaign::trade::{Quantity, StoreBalance, StoreGoods};

    fn numbered<T>(id: u16, state: T) -> Option<Numbered<T>> {
        Some(Numbered { id, state })
    }

    fn balances() -> StoreBalances {
        StoreBalances(vec![StoreBalance {
            store: "merchantoutpost".to_owned(),
            balance: 5000,
        }])
    }

    fn crate_of(item: &str) -> GoodsState<PurchaseLine> {
        GoodsState {
            lines: StoreLines(vec![StoreGoods {
                store: "merchantoutpost".to_owned(),
                lines: vec![PurchaseLine {
                    item: item.to_owned(),
                    immediate: false,
                    quantity: Quantity(12),
                }],
            }]),
            balances: balances(),
        }
    }

    /// An update with every part.
    fn full() -> CampaignUpdate {
        CampaignUpdate {
            first_round: true,
            campaign_id: 1,
            round_id: 2,
            save_id: 3,
            map_seed: "seed".to_owned(),
            repairs: numbered(
                4,
                PaidRepairs {
                    hull: true,
                    items: false,
                    shuttles: true,
                },
            ),
            map: numbered(
                5,
                MapState {
                    force_map: true,
                    debug_teleport: false,
                    current: Place(Some(6)),
                    selected: Place(None),
                    missions: vec![
                        MissionOffer {
                            mission: "salvage".to_owned(),
                            connection: Some(1),
                        },
                        MissionOffer {
                            mission: "here".to_owned(),
                            connection: None,
                        },
                    ],
                    chosen: vec![1],
                    balances: balances(),
                },
            ),
            owned_subs: numbered(7, OwnedSubs(vec![0, 9])),
            refit: numbered(
                8,
                RefitState {
                    upgrades: vec![UpgradeLine {
                        upgrade: "increasewallhealth".to_owned(),
                        category: "hull".to_owned(),
                        level: 2,
                    }],
                    swaps: vec![SwapLine {
                        item: 77,
                        replacement: String::new(),
                    }],
                },
            ),
            buy_crate: numbered(9, crate_of("a")),
            sub_sell_crate: numbered(10, crate_of("b")),
            purchases: numbered(11, crate_of("c")),
            sales: numbered(
                12,
                GoodsState {
                    lines: StoreLines(vec![StoreGoods {
                        store: "merchantoutpost".to_owned(),
                        lines: vec![SoldLine {
                            item: "steel".to_owned(),
                            entity: 300,
                            removed: true,
                            seller: 1,
                            origin: 1,
                        }],
                    }]),
                    balances: StoreBalances::default(),
                },
            ),
            standings: numbered(
                13,
                Standings(vec![Standing {
                    faction: "coalition".to_owned(),
                    reputation: -12.5,
                }]),
            ),
            character: numbered(
                14,
                Some(CharacterInfoState {
                    id: 15,
                    name: "Somebody".to_owned(),
                    ..CharacterInfoState::default()
                }),
            ),
        }
    }

    #[test]
    fn every_part_round_trips_alone_and_together() {
        let full = full();
        round_trip(&full);
        assert_eq!(full.parts().iter().count(), CampaignFlag::ALL.len());
        round_trip(&CampaignUpdate::default());
        let empty = CampaignUpdate::default();
        round_trip(&CampaignUpdate {
            map: full.map.clone(),
            ..empty.clone()
        });
        round_trip(&CampaignUpdate {
            refit: full.refit.clone(),
            owned_subs: full.owned_subs.clone(),
            ..empty.clone()
        });
        round_trip(&CampaignUpdate {
            character: numbered(1, None),
            ..empty
        });
    }

    #[test]
    fn the_block_byte_by_byte() {
        let update = CampaignUpdate {
            first_round: true,
            campaign_id: 2,
            round_id: 3,
            save_id: 4,
            map_seed: "a".to_owned(),
            repairs: numbered(
                5,
                PaidRepairs {
                    hull: true,
                    items: false,
                    shuttles: true,
                },
            ),
            ..CampaignUpdate::default()
        };
        // The parts, then a flag that moves everything behind it by one bit.
        assert_eq!(
            bytes_of(&update),
            [
                1,
                0,
                1 | 2 << 1,
                3 << 1,
                4 << 1,
                0,
                1 << 1,
                b'a' << 1,
                5 << 1,
                0,
                // The last bit of the number, then hull, items and shuttles.
                1 << 1 | 1 << 3
            ]
        );
    }

    #[test]
    fn the_submarines_come_before_the_upgrades() {
        let update = CampaignUpdate {
            owned_subs: numbered(0x1111, OwnedSubs::default()),
            refit: numbered(0x2222, RefitState::default()),
            ..CampaignUpdate::default()
        };
        let mut r = BitWriter::new();
        update.write(&mut r);
        let bytes = r.finish();
        let mut r = BitReader::new(&bytes);
        // Parts, flag, two ids, the save and an empty text.
        r.set_bit_position(16 + 1 + 8 + 8 + 16 + 8);
        assert_eq!(r.read_u16(), Ok(0x1111));
    }

    #[test]
    fn unknown_parts_and_false_counts_are_refused() {
        refuses::<CampaignUpdate>(&[0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // Owned submarines: 65535 of them, and none follows.
        refuses::<Numbered<OwnedSubs>>(&[1, 0, 0xFF, 0xFF, 0]);
    }
}
